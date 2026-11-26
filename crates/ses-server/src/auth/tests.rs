use std::sync::Arc;

use ses_graph::GraphDb;
use ses_ports::auth::{NewPerson, SetPassword, UpdatePerson};
use ses_ports::{Graph, NodeRef, Principal, Role, SesError, spaces};

use super::*;

fn setup() -> (Auth, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let graph = Arc::new(GraphDb::open(dir.path()).unwrap());
    graph.declare(&[spaces::PERSON, spaces::SESSION]).unwrap();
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
        graph.declare(&[spaces::PERSON, spaces::SESSION]).unwrap();
        let auth = Auth::new(graph).unwrap();
        let boot = auth.ensure_admin("a@b.co", None).unwrap().unwrap();
        assert!(boot.generated_password.is_some());
    }
    let graph = Arc::new(GraphDb::open(dir.path()).unwrap());
    graph.declare(&[spaces::PERSON, spaces::SESSION]).unwrap();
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
