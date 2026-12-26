use std::sync::Arc;

use ses_graph::GraphDb;
use ses_ports::auth::{NewPerson, SetPassword, UpdatePerson};
use ses_ports::{Graph, NodeRef, Principal, Role, SesError, spaces};

use super::*;

fn setup() -> (Auth, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let graph = Arc::new(GraphDb::open(dir.path()).unwrap());
    graph.declare(&[spaces::PERSON, spaces::SESSION, spaces::PERSON_PREFS]).unwrap();
    let auth = Auth::new(graph).unwrap();
    auth.ensure_admin("Admin@Example.com", Some("correct horse battery".into()))
        .unwrap();
    (auth, dir)
}

fn new_person(email: &str, roles: Vec<Role>) -> NewPerson {
    NewPerson {
        name: "Pat".into(),
        email: email.into(),
        password: "a long enough password".into(),
        roles,
    }
}

#[test]
fn login_issues_tokens_and_authenticates() {
    let (auth, _d) = setup();
    let login = auth
        .login(" admin@example.com ", "correct horse battery")
        .unwrap();
    assert!(login.principal.is_admin());
    let who = auth.authenticate(&login.tokens.access).unwrap();
    assert_eq!(who.principal.email, "admin@example.com");
    assert!(auth.authenticate("nonsense").is_none());
}

#[test]
fn wrong_password_and_unknown_email_look_the_same_then_lock_out() {
    let (auth, _d) = setup();
    let a = auth
        .login("admin@example.com", "nope nope nope")
        .unwrap_err();
    let b = auth
        .login("ghost@example.com", "nope nope nope")
        .unwrap_err();
    assert_eq!(a, b);
    for _ in 0..MAX_FAILURES {
        let _ = auth.login("admin@example.com", "bad bad bad bad");
    }
    let locked = auth
        .login("admin@example.com", "correct horse battery")
        .unwrap_err();
    assert!(locked.message().contains("Too many"));
}

#[test]
fn refresh_rotates_and_replay_revokes_the_session() {
    let (auth, _d) = setup();
    let first = auth
        .login("admin@example.com", "correct horse battery")
        .unwrap()
        .tokens;
    let second = auth.refresh(&first.refresh).unwrap();
    assert_ne!(first.refresh, second.refresh);
    assert!(auth.authenticate(&second.access).is_some());

    // Replaying the old token fails and kills the session, even for the new token.
    assert!(auth.refresh(&first.refresh).is_err());
    assert!(auth.refresh(&second.refresh).is_err());
    assert!(auth.authenticate(&second.access).is_none());
}

#[test]
fn malformed_refresh_tokens_are_rejected() {
    let (auth, _d) = setup();
    for bad in [
        "",
        "abc",
        "x.y",
        "9.0000000000000a.secret",
        "2.00000000000001.secret",
    ] {
        assert!(
            matches!(auth.refresh(bad), Err(SesError::Unauthorized(_))),
            "{bad}"
        );
    }
}

#[test]
fn logout_ends_the_session() {
    let (auth, _d) = setup();
    let login = auth
        .login("admin@example.com", "correct horse battery")
        .unwrap();
    let who = auth.authenticate(&login.tokens.access).unwrap();
    auth.logout(who.session).unwrap();
    assert!(auth.authenticate(&login.tokens.access).is_none());
    assert!(auth.refresh(&login.tokens.refresh).is_err());
}

#[test]
fn people_validation_and_uniqueness() {
    let (auth, _d) = setup();
    auth.create_person(new_person("pat@example.com", vec![Role::Engineer]))
        .unwrap();
    assert!(matches!(
        auth.create_person(new_person("PAT@example.com", vec![Role::Drafter])),
        Err(SesError::Conflict(_))
    ));
    assert!(matches!(
        auth.create_person(new_person("not-an-email", vec![Role::Drafter])),
        Err(SesError::Invalid(_))
    ));
    assert!(matches!(
        auth.create_person(new_person("x@y.com", vec![])),
        Err(SesError::Invalid(_))
    ));
    let mut short = new_person("x@y.com", vec![Role::Drafter]);
    short.password = "short".into();
    assert!(matches!(
        auth.create_person(short),
        Err(SesError::Invalid(_))
    ));
}

#[test]
fn deactivating_signs_the_person_out_and_the_last_admin_is_protected() {
    let (auth, _d) = setup();
    let pat = auth
        .create_person(new_person("pat@example.com", vec![Role::Engineer]))
        .unwrap();
    let login = auth
        .login("pat@example.com", "a long enough password")
        .unwrap();
    auth.update_person(
        pat.id,
        UpdatePerson {
            active: Some(false),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(auth.authenticate(&login.tokens.access).is_none());
    assert!(auth.refresh(&login.tokens.refresh).is_err());
    assert!(
        auth.login("pat@example.com", "a long enough password")
            .is_err()
    );

    let admin = auth
        .login("admin@example.com", "correct horse battery")
        .unwrap()
        .principal;
    let blocked = auth
        .update_person(
            admin.person,
            UpdatePerson {
                active: Some(false),
                ..Default::default()
            },
        )
        .unwrap_err();
    assert!(matches!(blocked, SesError::Conflict(_)));
    let blocked = auth
        .update_person(
            admin.person,
            UpdatePerson {
                roles: Some(vec![Role::Engineer]),
                ..Default::default()
            },
        )
        .unwrap_err();
    assert!(matches!(blocked, SesError::Conflict(_)));
}

#[test]
fn role_changes_apply_to_the_next_request() {
    let (auth, _d) = setup();
    let pat = auth
        .create_person(new_person("pat@example.com", vec![Role::Drafter]))
        .unwrap();
    let login = auth
        .login("pat@example.com", "a long enough password")
        .unwrap();
    assert!(
        !auth
            .authenticate(&login.tokens.access)
            .unwrap()
            .principal
            .can_create_projects()
    );
    auth.update_person(
        pat.id,
        UpdatePerson {
            roles: Some(vec![Role::Engineer, Role::Engineer]),
            ..Default::default()
        },
    )
    .unwrap();
    let who = auth.authenticate(&login.tokens.access).unwrap();
    assert_eq!(who.principal.roles, vec![Role::Engineer]);
}

#[test]
fn password_changes_keep_only_the_current_session_for_self() {
    let (auth, _d) = setup();
    let pat = auth
        .create_person(new_person("pat@example.com", vec![Role::Drafter]))
        .unwrap();
    let one = auth
        .login("pat@example.com", "a long enough password")
        .unwrap();
    let two = auth
        .login("pat@example.com", "a long enough password")
        .unwrap();
    let actor = auth.authenticate(&one.tokens.access).unwrap();

    auth.set_password(
        &actor,
        pat.id,
        SetPassword {
            password: "brand new password".into(),
        },
    )
    .unwrap();
    assert!(auth.authenticate(&one.tokens.access).is_some());
    assert!(auth.authenticate(&two.tokens.access).is_none());
    assert!(
        auth.login("pat@example.com", "a long enough password")
            .is_err()
    );
    assert!(auth.login("pat@example.com", "brand new password").is_ok());

    // Not allowed to change someone else's password without admin.
    let admin = auth
        .login("admin@example.com", "correct horse battery")
        .unwrap()
        .principal;
    let err = auth
        .set_password(
            &actor,
            admin.person,
            SetPassword {
                password: "hijack hijack".into(),
            },
        )
        .unwrap_err();
    assert!(matches!(err, SesError::Forbidden(_)));
}

#[test]
fn directory_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    {
        let graph = Arc::new(GraphDb::open(dir.path()).unwrap());
        graph.declare(&[spaces::PERSON, spaces::SESSION, spaces::PERSON_PREFS]).unwrap();
        let auth = Auth::new(graph).unwrap();
        let boot = auth.ensure_admin("a@b.co", None).unwrap().unwrap();
        assert!(boot.generated_password.is_some());
    }
    let graph = Arc::new(GraphDb::open(dir.path()).unwrap());
    graph.declare(&[spaces::PERSON, spaces::SESSION, spaces::PERSON_PREFS]).unwrap();
    let auth = Auth::new(graph).unwrap();
    assert!(auth.ensure_admin("a@b.co", None).unwrap().is_none());
    assert_eq!(
        auth.list_people(&Principal {
            person: NodeRef::new(1, 1),
            name: String::new(),
            email: String::new(),
            roles: vec![Role::Admin]
        })
        .len(),
        1
    );
}

#[test]
fn prefs_are_a_cbor_node_linked_to_the_person_and_survive_a_restart() {
    use ses_ports::ExpectVersion;
    use ses_ports::auth::Prefs;
    let dir = tempfile::tempdir().unwrap();
    let person;
    {
        let graph = Arc::new(GraphDb::open(dir.path()).unwrap());
        graph
            .declare(&[spaces::PERSON, spaces::SESSION, spaces::PERSON_PREFS])
            .unwrap();
        let auth = Auth::new(graph.clone()).unwrap();
        auth.ensure_admin("a@b.co", Some("correct horse battery".into()))
            .unwrap();
        person = auth.login("a@b.co", "correct horse battery").unwrap().principal.person;
        assert_eq!(auth.prefs(person).unwrap(), Prefs::default(), "nothing saved yet");
        let want = Prefs {
            hidden_home_dashboards: vec!["invoices".into()],
            look: ses_ports::auth::Look::Light,
            version: 0,
        };
        let saved = auth
            .set_prefs(person, want.clone(), ExpectVersion { version: Some(0) })
            .unwrap();
        assert_eq!(saved.version, 1);
        // A save on top of an older copy is refused.
        assert!(matches!(
            auth.set_prefs(person, want.clone(), ExpectVersion { version: Some(0) }),
            Err(SesError::Conflict(_))
        ));
        // A second save rewrites the same node instead of adding one.
        let saved = auth
            .set_prefs(person, want.clone(), ExpectVersion { version: Some(1) })
            .unwrap();
        assert_eq!(saved.version, 2);
        assert_eq!(auth.prefs(person).unwrap().look, ses_ports::auth::Look::Light);
        let nodes = graph.list(spaces::PERSON_PREFS).unwrap();
        assert_eq!(nodes.len(), 1);
        let (node, bytes) = &nodes[0];
        assert!(ses_ports::cbor::is_cbor(bytes), "stored as CBOR, not JSON");
        assert!(!bytes.windows(8).any(|w| w == b"hidden_h"), "no field names stored");
        let edges = graph.edges_at(node, Some(prefs::PREFS_OF)).unwrap();
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].role("person"), Some(person));
    }
    let graph = Arc::new(GraphDb::open(dir.path()).unwrap());
    graph
        .declare(&[spaces::PERSON, spaces::SESSION, spaces::PERSON_PREFS])
        .unwrap();
    let auth = Auth::new(graph).unwrap();
    let back = auth.prefs(person).unwrap();
    assert_eq!(back.hidden_home_dashboards, vec!["invoices".to_string()]);
    assert_eq!(back.version, 2);
}

#[test]
fn a_pay_rate_is_its_owners_alone_and_keeps_their_other_prefs() {
    use rust_decimal::Decimal;
    use ses_ports::ExpectVersion;
    use ses_ports::auth::{PayRate, Prefs};
    let dir = tempfile::tempdir().unwrap();
    let graph = Arc::new(GraphDb::open(dir.path()).unwrap());
    graph.declare(&[spaces::PERSON, spaces::SESSION, spaces::PERSON_PREFS]).unwrap();
    let auth = Auth::new(graph).unwrap();
    auth.ensure_admin("a@b.co", Some("correct horse battery".into())).unwrap();
    let admin = auth.login("a@b.co", "correct horse battery").unwrap().principal;
    let sam = auth
        .create_person(NewPerson {
            name: "Sam".into(),
            email: "sam@b.co".into(),
            password: "another long password".into(),
            roles: vec![Role::Drafter],
        })
        .unwrap()
        .id;
    let pay = |cents| PayRate { hourly: Some(Decimal::new(cents, 2)) };

    assert_eq!(auth.pay_rate(sam).unwrap(), PayRate::default());
    let prefs = Prefs { hidden_home_dashboards: vec!["invoices".into()], ..Prefs::default() };
    auth.set_prefs(sam, prefs, ExpectVersion { version: Some(0) }).unwrap();
    assert_eq!(auth.set_pay_rate(sam, pay(8550)).unwrap(), pay(8550));

    // The administrator's own answer is their own, and the directory they
    // may read says nothing about pay.
    assert_eq!(auth.pay_rate(admin.person).unwrap(), PayRate::default());
    let seen = serde_json::to_string(&auth.list_people(&admin)).unwrap();
    assert!(!seen.contains("85.5") && !seen.contains("pay"), "{seen}");

    // Each half of the record survives a save of the other.
    let kept = auth.prefs(sam).unwrap();
    assert_eq!(kept.hidden_home_dashboards, ["invoices"]);
    let version = Some(kept.version);
    auth.set_prefs(sam, Prefs::default(), ExpectVersion { version }).unwrap();
    assert_eq!(auth.pay_rate(sam).unwrap(), pay(8550));

    assert!(matches!(auth.set_pay_rate(sam, pay(-100)), Err(SesError::Invalid(_))));
    assert!(matches!(auth.set_pay_rate(sam, pay(2_000_000)), Err(SesError::Invalid(_))));
    assert_eq!(auth.pay_rate(sam).unwrap(), pay(8550), "a refused figure changes nothing");
    assert_eq!(auth.set_pay_rate(sam, pay(0)).unwrap(), PayRate::default());
}
