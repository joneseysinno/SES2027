//! End-to-end through the real router: auth layer, suite routes, real graph.

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use ses_blobs::LocalBlobs;
use ses_graph::GraphDb;
use tower::ServiceExt;

struct Harness {
    router: Router,
    _dir: tempfile::TempDir,
}

fn harness() -> Harness {
    harness_on().0
}

/// A server, and the database under it.
fn harness_on() -> (Harness, Arc<GraphDb>) {
    let dir = tempfile::tempdir().unwrap();
    let graph = Arc::new(GraphDb::open(dir.path()).unwrap());
    let blobs = Arc::new(LocalBlobs::open(dir.path(), None).unwrap());
    let app = ses_server::build(graph.clone(), blobs, ses_server::Company::default(), false).unwrap();
    app.auth
        .ensure_admin("admin@ses.test", Some("admin password 1".into()))
        .unwrap();
    (Harness { router: app.router, _dir: dir }, graph)
}

async fn call(
    h: &Harness,
    method: Method,
    path: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut req = Request::builder().method(method).uri(path);
    if let Some(t) = token {
        req = req.header("authorization", format!("Bearer {t}"));
    }
    let req = match body {
        Some(b) => req
            .header("content-type", "application/json")
            .body(Body::from(b.to_string()))
            .unwrap(),
        None => req.body(Body::empty()).unwrap(),
    };
    let response = h.router.clone().oneshot(req).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, value)
}

async fn login(h: &Harness, email: &str, password: &str) -> Value {
    let (status, body) = call(
        h,
        Method::POST,
        "/api/auth/login",
        None,
        Some(json!({ "email": email, "password": password })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

#[tokio::test]
async fn health_is_public_and_the_api_is_not() {
    let h = harness();
    assert_eq!(
        call(&h, Method::GET, "/health", None, None).await.0,
        StatusCode::OK
    );
    assert_eq!(
        call(&h, Method::GET, "/api/project/projects", None, None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(&h, Method::GET, "/api/people", Some("bogus"), None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    let (status, body) = call(
        &h,
        Method::POST,
        "/api/auth/login",
        None,
        Some(json!({ "email": "admin@ses.test", "password": "wrong password" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(body["error"].as_str().unwrap().contains("Incorrect"));
}

#[tokio::test]
async fn admin_creates_people_and_a_project_runs_through_the_api() {
    let h = harness();
    let admin = login(&h, "admin@ses.test", "admin password 1").await;
    let admin_token = admin["tokens"]["access"].as_str().unwrap().to_string();

    let (status, eng) = call(
        &h,
        Method::POST,
        "/api/people",
        Some(&admin_token),
        Some(json!({ "name": "Erin", "email": "erin@ses.test", "password": "erin password 1", "roles": ["engineer"] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{eng}");
    let erin = login(&h, "erin@ses.test", "erin password 1").await;
    let token = erin["tokens"]["access"].as_str().unwrap().to_string();

    // Non-admins cannot manage people but can read the directory.
    let (status, _) = call(&h, Method::POST, "/api/people", Some(&token), Some(json!({ "name": "X", "email": "x@ses.test", "password": "x password 12", "roles": ["drafter"] }))).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, people) = call(&h, Method::GET, "/api/people", Some(&token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(people.as_array().unwrap().len(), 2);
    assert!(
        people.to_string().find("password").is_none(),
        "credentials must never be listed"
    );

    let (status, me) = call(&h, Method::GET, "/api/auth/me", Some(&token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["email"], "erin@ses.test");

    let (status, client) = call(
        &h,
        Method::POST,
        "/api/project/clients",
        Some(&token),
        Some(json!({ "name": "Acme", "email": "", "notes": "" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{client}");
    let (status, project) = call(
        &h,
        Method::POST,
        "/api/project/projects",
        Some(&token),
        Some(json!({ "code": "2027-010", "name": "Crane pad", "description": "", "client": client["id"] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{project}");
    let pid = project["id"].as_str().unwrap();

    let (status, task) = call(
        &h,
        Method::POST,
        &format!("/api/project/projects/{pid}/tasks"),
        Some(&token),
        Some(json!({ "name": "Bearing check", "description": "", "assignee": null })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{task}");

    let (status, entry) = call(
        &h,
        Method::POST,
        "/api/project/time",
        Some(&token),
        Some(json!({ "task": task["id"], "date": "2026-01-05", "minutes": 90, "note": "calc", "billable": true })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{entry}");
    let eid = entry["id"].as_str().unwrap();
    let (status, _) = call(
        &h,
        Method::POST,
        &format!("/api/project/time/{eid}/submit"),
        Some(&token),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, pending) = call(
        &h,
        Method::GET,
        "/api/project/time/pending",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(pending.as_array().unwrap().len(), 1);
    let (status, approved) = call(
        &h,
        Method::POST,
        &format!("/api/project/time/{eid}/approve"),
        Some(&token),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(approved["status"], "approved");

    let (status, detail) = call(
        &h,
        Method::GET,
        &format!("/api/project/projects/{pid}"),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["tasks"].as_array().unwrap().len(), 1);

    let (status, _) = call(
        &h,
        Method::GET,
        "/api/project/projects/not-a-ref",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // The analysis suite runs through the same layer and reports to the project feed.
    let (status, run) = call(
        &h,
        Method::POST,
        &format!("/api/analysis/projects/{pid}/runs"),
        Some(&token),
        Some(json!({
            "calculator": "crane_pad_bearing",
            "title": "Pad A",
            "input": { "outrigger_reaction_kips": 60.0, "pad_length_ft": 6.0, "pad_width_ft": 6.0, "allowable_pressure_psf": 2500.0 }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{run}");
    assert_eq!(run["result"]["passes"], true);
    let rid = run["id"].as_str().unwrap();
    let (status, fetched) = call(
        &h,
        Method::GET,
        &format!("/api/analysis/runs/{rid}"),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(fetched["title"], "Pad A");
    let (_, feed) = call(
        &h,
        Method::GET,
        &format!("/api/project/projects/{pid}/activity"),
        Some(&token),
        None,
    )
    .await;
    assert!(
        feed.to_string()
            .contains("ran Crane pad bearing check: Pad A"),
        "{feed}"
    );
    let (status, calcs) = call(
        &h,
        Method::GET,
        "/api/analysis/calculators",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let ids: Vec<&str> = calcs
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["id"].as_str())
        .collect();
    assert!(ids.contains(&"crane_pad_bearing"));
    assert!(ids.contains(&"site_criteria"));
    assert!(ids.contains(&"seismic_criteria"));
    assert!(ids.contains(&"design_criteria"));
    assert!(ids.contains(&"beam"));

    // The same run is a calc node on /api/calc; issuing it freezes it for
    // every suite that shows it.
    let (status, node) = call(&h, Method::GET, &format!("/api/calc/nodes/{rid}"), Some(&token), None).await;
    assert_eq!(status, StatusCode::OK, "{node}");
    assert_eq!(node["method"], "crane_pad_bearing");
    assert_eq!(node["governing"][0]["label"], "Bearing");
    let (status, methods) = call(&h, Method::GET, "/api/calc/methods", Some(&token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(methods.as_array().unwrap().len() >= 14);
    let (status, issued) = call(&h, Method::POST, &format!("/api/calc/nodes/{rid}/issue"), Some(&token), Some(json!({ "issued": true }))).await;
    assert_eq!(status, StatusCode::OK, "{issued}");
    assert!(issued["issued_at"].is_number());
    let (status, _) = call(
        &h,
        Method::PUT,
        &format!("/api/analysis/runs/{rid}"),
        Some(&token),
        Some(json!({ "title": "Pad A", "input": { "outrigger_reaction_kips": 70.0, "pad_length_ft": 6.0, "pad_width_ft": 6.0, "allowable_pressure_psf": 2500.0 } })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "issued calcs are frozen");
    let (_, fetched) = call(&h, Method::GET, &format!("/api/analysis/runs/{rid}"), Some(&token), None).await;
    assert!(fetched["issued_at"].is_number());
    assert_eq!(
        call(&h, Method::GET, "/api/analysis/calculators", None, None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );

    // A drafter outside the project sees nothing and is refused detail.
    let (status, _) = call(&h, Method::POST, "/api/people", Some(&admin_token), Some(json!({ "name": "Dee", "email": "dee@ses.test", "password": "dee password 12", "roles": ["drafter"] }))).await;
    assert_eq!(status, StatusCode::CREATED);
    let dee = login(&h, "dee@ses.test", "dee password 12").await;
    let dee_token = dee["tokens"]["access"].as_str().unwrap();
    let (_, list) = call(
        &h,
        Method::GET,
        "/api/project/projects",
        Some(dee_token),
        None,
    )
    .await;
    assert!(list.as_array().unwrap().is_empty());
    let (status, _) = call(
        &h,
        Method::GET,
        &format!("/api/project/projects/{pid}"),
        Some(dee_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(
        &h,
        Method::GET,
        &format!("/api/analysis/runs/{rid}"),
        Some(dee_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn refresh_and_logout_over_http() {
    let h = harness();
    let login = login(&h, "admin@ses.test", "admin password 1").await;
    let refresh = login["tokens"]["refresh"].as_str().unwrap();
    let access = login["tokens"]["access"].as_str().unwrap();

    let (status, pair) = call(
        &h,
        Method::POST,
        "/api/auth/refresh",
        None,
        Some(json!({ "refresh": refresh })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{pair}");
    let new_access = pair["access"].as_str().unwrap();
    assert_eq!(
        call(&h, Method::GET, "/api/auth/me", Some(new_access), None)
            .await
            .0,
        StatusCode::OK
    );

    assert_eq!(
        call(&h, Method::POST, "/api/auth/logout", Some(new_access), None)
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        call(&h, Method::GET, "/api/auth/me", Some(new_access), None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(&h, Method::GET, "/api/auth/me", Some(access), None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    let (status, _) = call(
        &h,
        Method::POST,
        "/api/auth/refresh",
        None,
        Some(json!({ "refresh": pair["refresh"] })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

async fn raw(h: &Harness, path: &str, token: &str) -> (StatusCode, String, Vec<u8>) {
    let req = Request::builder()
        .uri(path)
        .header("authorization", format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap();
    let response = h.router.clone().oneshot(req).await.unwrap();
    let status = response.status();
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let bytes = response
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec();
    (status, content_type, bytes)
}

/// Time approved in the project suite flows into an invoice through the ports,
/// locks the time, and ends as a PDF with payments tracked.
#[tokio::test]
async fn approved_time_becomes_an_invoice_with_payments_and_a_pdf() {
    let h = harness();
    let admin = login(&h, "admin@ses.test", "admin password 1").await;
    let token = admin["tokens"]["access"].as_str().unwrap().to_string();
    let t = Some(token.as_str());

    let (_, client) = call(
        &h,
        Method::POST,
        "/api/project/clients",
        t,
        Some(json!({ "name": "Acme Steel", "email": "ap@acme.test", "notes": "" })),
    )
    .await;
    let (_, project) = call(&h, Method::POST, "/api/project/projects", t, Some(json!({ "code": "2027-020", "name": "Mezzanine", "description": "", "client": client["id"] }))).await;
    let pid = project["id"].as_str().unwrap();
    let (_, task) = call(
        &h,
        Method::POST,
        &format!("/api/project/projects/{pid}/tasks"),
        t,
        Some(json!({ "name": "Framing", "description": "", "assignee": null })),
    )
    .await;
    let (_, entry) = call(&h, Method::POST, "/api/project/time", t, Some(json!({ "task": task["id"], "date": "2026-01-05", "minutes": 90, "note": "Beam sizing", "billable": true }))).await;
    let eid = entry["id"].as_str().unwrap();
    call(
        &h,
        Method::POST,
        &format!("/api/project/time/{eid}/submit"),
        t,
        Some(json!({})),
    )
    .await;
    call(
        &h,
        Method::POST,
        &format!("/api/project/time/{eid}/approve"),
        t,
        Some(json!({})),
    )
    .await;

    // No rate yet: the invoice cannot be drafted.
    let (status, body) = call(
        &h,
        Method::POST,
        "/api/invoice/invoices",
        t,
        Some(json!({ "project": pid })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    let (status, rate) = call(
        &h,
        Method::PUT,
        &format!("/api/invoice/projects/{pid}/rate"),
        t,
        Some(json!({ "hourly_rate": "150.00" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{rate}");
    assert_eq!(rate["hourly_rate"], "150.00");

    let (status, draft) = call(
        &h,
        Method::POST,
        "/api/invoice/invoices",
        t,
        Some(json!({ "project": pid, "notes": "Net 30" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    assert_eq!(draft["summary"]["total"], "225.00");
    assert_eq!(draft["summary"]["status"], "draft");
    assert_eq!(
        draft["lines"][0]["person_name"], "Administrator",
        "names come from the people directory"
    );
    let iid = draft["summary"]["id"].as_str().unwrap();

    // The project suite now treats the hours as billed.
    let (_, mine) = call(&h, Method::GET, "/api/project/time/mine", t, None).await;
    assert_eq!(mine[0]["billed"], true);
    let (status, _) = call(
        &h,
        Method::DELETE,
        &format!("/api/project/time/{eid}"),
        t,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, issued) = call(
        &h,
        Method::POST,
        &format!("/api/invoice/invoices/{iid}/issue"),
        t,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{issued}");
    assert!(
        issued["summary"]["number"]
            .as_str()
            .unwrap()
            .ends_with("-0001")
    );

    let today = {
        let d = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
            / 86_400;
        // 1970-01-01 + d days, via the civil-date algorithm.
        let z = d as i64 + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = doy - (153 * mp + 2) / 5 + 1;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        format!(
            "{:04}-{:02}-{:02}",
            yoe + era * 400 + if month <= 2 { 1 } else { 0 },
            month,
            day
        )
    };
    let (status, partial) = call(
        &h,
        Method::POST,
        &format!("/api/invoice/invoices/{iid}/payments"),
        t,
        Some(json!({ "amount": "100.00", "date": today, "method": "check", "reference": "1042" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{partial}");
    assert_eq!(partial["summary"]["status"], "partial");
    assert_eq!(partial["summary"]["balance"], "125.00");
    let (status, _) = call(
        &h,
        Method::POST,
        &format!("/api/invoice/invoices/{iid}/payments"),
        t,
        Some(json!({ "amount": "125.01", "date": today, "method": "check" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, content_type, bytes) =
        raw(&h, &format!("/api/invoice/invoices/{iid}/pdf"), &token).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(content_type, "application/pdf");
    assert!(bytes.starts_with(b"%PDF-"));

    let (status, list) = call(
        &h,
        Method::GET,
        &format!("/api/invoice/invoices?project={pid}"),
        t,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list.as_array().unwrap().len(), 1);

    // A drafter cannot see invoicing at all.
    call(&h, Method::POST, "/api/people", t, Some(json!({ "name": "Dee", "email": "dee@ses.test", "password": "dee password 12", "roles": ["drafter"] }))).await;
    let dee = login(&h, "dee@ses.test", "dee password 12").await;
    let dee_token = dee["tokens"]["access"].as_str().unwrap();
    assert_eq!(
        call(
            &h,
            Method::GET,
            "/api/invoice/invoices",
            Some(dee_token),
            None
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        raw(&h, &format!("/api/invoice/invoices/{iid}/pdf"), dee_token)
            .await
            .0,
        StatusCode::FORBIDDEN
    );

    // Beside the project's pages (ADR 0229): what it is and what it is linked
    // to, across the suites. Off the project, nothing; on it, no invoice.
    let around = format!("/api/graph/projects/{pid}/around/{pid}");
    let suites = |near: &Value| -> Vec<String> {
        near["links"].as_array().unwrap().iter().map(|l| l["other"]["info"]["suite"].as_str().unwrap_or("").to_string()).collect()
    };
    let (status, near) = call(&h, Method::GET, &around, t, None).await;
    assert_eq!(status, StatusCode::OK, "{near}");
    assert_eq!(near["info"]["title"], "2027-020 Mezzanine");
    assert!(suites(&near).contains(&"billing".to_string()), "{near}");
    assert!(suites(&near).contains(&"contacts".to_string()), "{near}");
    assert_ne!(call(&h, Method::GET, &around, Some(dee_token), None).await.0, StatusCode::OK);
    let (status, _) = call(&h, Method::POST, &format!("/api/project/projects/{pid}/members"), t, Some(json!({ "person": dee["principal"]["person"], "manager": false }))).await;
    assert!(status.is_success());
    let (status, near) = call(&h, Method::GET, &around, Some(dee_token), None).await;
    assert_eq!(status, StatusCode::OK, "{near}");
    assert!(suites(&near).contains(&"contacts".to_string()), "{near}");
    assert!(!near.to_string().contains("nvoice"), "a drafter is told of no invoice: {near}");
}

/// With the development bypass on, requests need no token and run as the admin.
#[tokio::test]
async fn dev_bypass_admits_requests_as_the_first_administrator() {
    let dir = tempfile::tempdir().unwrap();
    let graph = Arc::new(GraphDb::open(dir.path()).unwrap());
    let blobs = Arc::new(LocalBlobs::open(dir.path(), None).unwrap());
    let app = ses_server::build(graph, blobs, ses_server::Company::default(), true).unwrap();
    app.auth
        .ensure_admin("admin@ses.test", Some("admin password 1".into()))
        .unwrap();
    let h = Harness {
        router: app.router,
        _dir: dir,
    };

    let (status, me) = call(&h, Method::GET, "/api/auth/me", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["email"], "admin@ses.test");
    assert_eq!(
        call(&h, Method::GET, "/api/project/projects", None, None)
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        call(&h, Method::GET, "/api/people", None, None).await.0,
        StatusCode::OK
    );

    // Any credentials are accepted, and refresh keeps working for the desktop.
    let (status, login) = call(
        &h,
        Method::POST,
        "/api/auth/login",
        None,
        Some(json!({ "email": "x", "password": "y" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(
        &h,
        Method::POST,
        "/api/auth/refresh",
        None,
        Some(json!({ "refresh": login["tokens"]["refresh"] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

/// A project laid out from a starter template, worked through the planning
/// API, and seen by the drafter it was handed to.
#[tokio::test]
async fn a_starter_template_becomes_a_planned_project() {
    let h = harness();
    let admin = login(&h, "admin@ses.test", "admin password 1").await;
    let token = admin["tokens"]["access"].as_str().unwrap().to_string();
    let (status, _) = call(&h, Method::POST, "/api/people", Some(&token), Some(json!({ "name": "Dee", "email": "dee@ses.test", "password": "dee password 12", "roles": ["drafter"] }))).await;
    assert_eq!(status, StatusCode::CREATED);
    let dee = login(&h, "dee@ses.test", "dee password 12").await;
    let dee_id = dee["principal"]["person"].as_str().unwrap().to_string();
    let dee_token = dee["tokens"]["access"].as_str().unwrap().to_string();

    let (status, templates) =
        call(&h, Method::GET, "/api/plan/templates", Some(&token), None).await;
    assert_eq!(status, StatusCode::OK);
    let names: Vec<&str> = templates
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert_eq!(names, ["Residential Wood", "Residential ICF", "BTH", "Lift Plans"]);
    let icf = templates[1]["id"].as_str().unwrap();

    let (status, copy) = call(
        &h,
        Method::POST,
        &format!("/api/plan/templates/{icf}/duplicate"),
        Some(&token),
        Some(json!({ "name": "ICF basement only" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{copy}");
    assert_eq!(copy["name"], "ICF basement only");

    let (_, client) = call(&h, Method::POST, "/api/project/clients", Some(&token), Some(json!({ "name": "Heritage Homes", "code": "HH" }))).await;
    let (status, plan) = call(
        &h,
        Method::POST,
        "/api/plan/projects",
        Some(&token),
        Some(json!({
            "project": { "code": "HH101", "name": "Bailey ICF", "client": client["id"], "category": "ICF" },
            "template": icf,
            "start": "2027-01-04",
            "leads": [{ "department": "Drafting", "person": dee_id }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{plan}");
    let pid = plan["project"]["id"].as_str().unwrap().to_string();
    let drafting: Vec<&Value> = plan["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["department"] == "Drafting")
        .collect();
    assert!(!drafting.is_empty());
    assert!(drafting.iter().all(|t| t["assignee"] == dee_id.as_str()));

    // The drafter sees the job, finds the work, and moves it along.
    let (status, mine) = call(&h, Method::GET, "/api/plan/my-work", Some(&dee_token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(mine.as_array().unwrap().len(), drafting.len());
    let tid = drafting[0]["id"].as_str().unwrap();
    let (status, after) = call(
        &h,
        Method::PATCH,
        &format!("/api/plan/tasks/{tid}"),
        Some(&dee_token),
        Some(json!({ "stage": "done" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{after}");
    // The project suite agrees the task is done, so time and invoices line up.
    let (_, detail) = call(&h, Method::GET, &format!("/api/project/projects/{pid}"), Some(&token), None).await;
    let task = detail["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == tid)
        .unwrap();
    assert_eq!(task["status"], "done");
    // And the feed says what happened.
    let (_, feed) = call(&h, Method::GET, &format!("/api/project/projects/{pid}/activity"), Some(&token), None).await;
    assert!(feed.to_string().contains("from template"), "{feed}");
}

#[tokio::test]
async fn a_card_timer_saves_tagged_time_that_invoices_at_its_type_of_work() {
    let h = harness();
    let admin = login(&h, "admin@ses.test", "admin password 1").await;
    let token = admin["tokens"]["access"].as_str().unwrap().to_string();

    // Anyone signed in can read the types of work (no money in it).
    let (status, classes) = call(&h, Method::GET, "/api/invoice/rate-classes", Some(&token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(classes[1], "Engineering");

    let (_, templates) = call(&h, Method::GET, "/api/plan/templates", Some(&token), None).await;
    let bth = templates[2]["id"].as_str().unwrap();
    let (_, client) = call(&h, Method::POST, "/api/project/clients", Some(&token), Some(json!({ "name": "Peak Cranes", "code": "PC" }))).await;
    let (status, plan) = call(&h, Method::POST, "/api/plan/projects", Some(&token), Some(json!({
        "project": { "code": "PC101", "name": "Spreader beam", "client": client["id"], "category": "BTH" },
        "template": bth, "start": "2027-01-04"
    }))).await;
    assert_eq!(status, StatusCode::CREATED, "{plan}");
    let pid = plan["project"]["id"].as_str().unwrap().to_string();
    let card = plan["tasks"].as_array().unwrap().iter().find(|t| t["department"] == "Engineering").unwrap().clone();
    let step = card["checklist"][0].clone();
    assert!(!step["key"].as_str().unwrap().is_empty());

    // Start on a step, check it is running, then stop with the real time.
    let (status, started) = call(&h, Method::POST, "/api/project/timer/start", Some(&token), Some(json!({
        "task": card["id"], "item": step["key"], "item_label": step["text"], "rate_class": "Engineering",
        "billable": true, "offset_minutes": -420
    }))).await;
    assert_eq!(status, StatusCode::OK, "{started}");
    let (_, now) = call(&h, Method::GET, "/api/project/timer", Some(&token), None).await;
    assert_eq!(now["running"], true);
    assert_eq!(now["item_label"], step["text"]);
    let (status, stopped) = call(&h, Method::POST, "/api/project/timer/stop", Some(&token), Some(json!({ "offset_minutes": -420, "minutes": 90 }))).await;
    assert_eq!(status, StatusCode::OK, "{stopped}");
    assert_eq!(stopped["saved"][0]["minutes"], 90);
    let (_, none) = call(&h, Method::GET, "/api/project/timer", Some(&token), None).await;
    assert!(none.is_null());

    // The card shows it, split by step.
    let (_, plan) = call(&h, Method::GET, &format!("/api/plan/projects/{pid}"), Some(&token), None).await;
    let card_now = plan["tasks"].as_array().unwrap().iter().find(|t| t["id"] == card["id"]).unwrap().clone();
    assert_eq!(card_now["time"]["minutes"], 90);
    assert_eq!(card_now["time"]["by_step"][0]["key"], step["key"]);

    // Submit, approve, and invoice at the office engineering rate.
    let entry = stopped["saved"][0]["entry"].as_str().unwrap().to_string();
    let (status, _) = call(&h, Method::POST, &format!("/api/project/time/{entry}/submit"), Some(&token), None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(&h, Method::POST, &format!("/api/project/time/{entry}/approve"), Some(&token), None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(&h, Method::PUT, "/api/invoice/rate-schedule", Some(&token), Some(json!({
        "classes": [{ "name": "Engineering", "hourly_rate": "160" }]
    }))).await;
    assert_eq!(status, StatusCode::OK);
    let (status, invoice) = call(&h, Method::POST, "/api/invoice/invoices", Some(&token), Some(json!({ "project": pid }))).await;
    assert_eq!(status, StatusCode::CREATED, "{invoice}");
    assert_eq!(invoice["lines"][0]["rate"], "160.00");
    assert_eq!(invoice["lines"][0]["amount"], "240.00");
    assert!(invoice["lines"][0]["description"].as_str().unwrap().starts_with("Engineering: "));
}

/// The spreader bar starter, related, sectioned and searched through the
/// drafting API.
#[tokio::test]
async fn a_drafting_assembly_is_related_through_the_api() {
    let h = harness();
    let admin = login(&h, "admin@ses.test", "admin password 1").await;
    let token = admin["tokens"]["access"].as_str().unwrap().to_string();
    let (_, client) = call(&h, Method::POST, "/api/project/clients", Some(&token), Some(json!({ "name": "Red Lift Co", "code": "RL" }))).await;
    let (status, project) = call(
        &h,
        Method::POST,
        "/api/project/projects",
        Some(&token),
        Some(json!({ "code": "2027-100", "name": "100t spreader bar", "description": "", "client": client["id"] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{project}");
    let pid = project["id"].as_str().unwrap();

    let (status, starters) = call(&h, Method::GET, "/api/draft/starters", Some(&token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(starters[0]["key"], "spreader_bar_100t");

    let (status, asm) = call(
        &h,
        Method::POST,
        &format!("/api/draft/projects/{pid}/assemblies"),
        Some(&token),
        Some(json!({ "starter": "spreader_bar_100t" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{asm}");
    assert_eq!(asm["parts"], 25);
    assert_eq!(asm["assembly"]["parts"][0]["shape"]["type"], "extrusion");
    let aid = asm["id"].as_str().unwrap();

    let (status, rel) = call(&h, Method::GET, &format!("/api/draft/assemblies/{aid}/relations"), Some(&token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(rel["relations"]["bores"].as_array().unwrap().len(), 35);

    let (status, hits) = call(
        &h,
        Method::POST,
        &format!("/api/draft/assemblies/{aid}/similar"),
        Some(&token),
        Some(json!({ "kind": "joint", "key": "P1|P5-N4", "k": 3 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{hits}");
    assert_eq!(hits.as_array().unwrap().len(), 3);

    let (status, moved) = call(
        &h,
        Method::POST,
        &format!("/api/draft/assemblies/{aid}/parts/P5-N4/move"),
        Some(&token),
        Some(json!({ "revision": 7, "by": [0.0, 0.0, 1.0] })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{moved}");

    let (status, _) = call(&h, Method::DELETE, &format!("/api/draft/assemblies/{aid}"), Some(&token), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn a_stale_save_is_refused_and_every_save_is_announced() {
    let h = harness();
    let admin = login(&h, "admin@ses.test", "admin password 1").await;
    let t = admin["tokens"]["access"].as_str().unwrap().to_string();

    // The feed needs a signed-in caller.
    assert_eq!(
        call(&h, Method::GET, "/api/changes", None, None).await.0,
        StatusCode::UNAUTHORIZED
    );
    let (status, start) = call(&h, Method::GET, "/api/changes", Some(&t), None).await;
    assert_eq!(status, StatusCode::OK, "{start}");
    let cursor = start["cursor"].as_str().unwrap().to_string();

    let (_, schedule) = call(&h, Method::GET, "/api/invoice/rate-schedule", Some(&t), None).await;
    let v = schedule["version"].as_u64().unwrap();
    let body = json!({ "classes": [{ "name": "Engineering", "hourly_rate": "150" }] });
    let (status, saved) = call(
        &h,
        Method::PUT,
        &format!("/api/invoice/rate-schedule?version={v}"),
        Some(&t),
        Some(body.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let v2 = saved["version"].as_u64().unwrap();
    assert_eq!(v2, v + 1);

    // A second save from the same stale copy is refused.
    let (status, _) = call(
        &h,
        Method::PUT,
        &format!("/api/invoice/rate-schedule?version={v}"),
        Some(&t),
        Some(body),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // The good save is on the feed, under the key screens open it by.
    let (status, feed) = call(
        &h,
        Method::GET,
        &format!("/api/changes?after={cursor}"),
        Some(&t),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{feed}");
    let changes = feed["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 1, "{feed}");
    assert_eq!(changes[0]["key"], json!(suite_invoice::keys::rate_schedule()));
    assert_eq!(changes[0]["revision"], json!(v2));
}

#[tokio::test]
async fn criteria_round_trip_over_http_and_publish_shared_values() {
    let h = harness();
    let admin = login(&h, "admin@ses.test", "admin password 1").await;
    let t = admin["tokens"]["access"].as_str().unwrap().to_string();
    call(&h, Method::POST, "/api/people", Some(&t), Some(json!({ "name": "Erin", "email": "erin@ses.test", "password": "erin password 1", "roles": ["engineer"] }))).await;
    let erin = login(&h, "erin@ses.test", "erin password 1").await;
    let token = erin["tokens"]["access"].as_str().unwrap().to_string();
    let (_, client) = call(&h, Method::POST, "/api/project/clients", Some(&token), Some(json!({ "name": "Acme", "email": "", "notes": "" }))).await;
    let (_, project) = call(&h, Method::POST, "/api/project/projects", Some(&token), Some(json!({ "code": "2027-010", "name": "X", "description": "", "client": client["id"] }))).await;
    let pid = project["id"].as_str().unwrap();
    let path = format!("/api/analysis/projects/{pid}/criteria");
    let (_, dto) = call(&h, Method::GET, &path, Some(&token), None).await;
    let mut c = dto["criteria"].clone();
    c["site"]["address"] = json!("1 Main St");
    c["wind_site"]["wind_speed_mph"] = json!(120.0);
    c["surfaces"] = json!([{ "id": "w1", "name": "Exterior wall", "kind": "wall", "dead_psf": 12.0,
        "occupancy": "no_live", "loads": [{ "load": "wind", "psf": 25.0 }, { "load": "seismic" }] }]);
    let (s, _) = call(&h, Method::PUT, &path, Some(&token), Some(json!({ "expected_revision": 0, "criteria": c }))).await;
    assert_eq!(s, StatusCode::OK);
    let (_, again) = call(&h, Method::GET, &path, Some(&token), None).await;
    assert_eq!(again["criteria"]["site"]["address"], json!("1 Main St"));
    assert_eq!(again["criteria"]["surfaces"][0]["loads"][0]["psf"], json!(25.0));

    let (s, values) = call(&h, Method::GET, &format!("{path}/values"), Some(&token), None).await;
    assert_eq!(s, StatusCode::OK);
    let keys: Vec<_> = values.as_array().unwrap().iter().map(|v| v["key"].as_str().unwrap().to_string()).collect();
    for k in ["material/fc", "wind/v", "surface/w1/dead", "surface/w1/wind"] {
        assert!(keys.iter().any(|x| x == k), "missing {k} in {keys:?}");
    }
}

/// The drafting window's wasm package is public, cross-origin, and typed so
/// the webview can stream-compile it (ADR 0025).
#[tokio::test]
async fn drafting_window_package_is_served_without_a_token() {
    let h = harness();
    for (file, mime) in [
        ("ses_wgpu_web.js", "text/javascript; charset=utf-8"),
        ("ses_wgpu_web_bg.wasm", "application/wasm"),
    ] {
        let req = Request::builder()
            .uri(format!("/assets/wgpu/{file}"))
            .body(Body::empty())
            .unwrap();
        let res = h.router.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK, "{file}");
        let hd = res.headers();
        assert_eq!(hd["content-type"], mime);
        assert_eq!(hd["access-control-allow-origin"], "*");
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        if file.ends_with(".wasm") {
            assert_eq!(&bytes[..4], b"\0asm");
        }
    }
    let req = Request::builder()
        .uri("/assets/wgpu/../Cargo.toml")
        .body(Body::empty())
        .unwrap();
    let res = h.router.clone().oneshot(req).await.unwrap();
    assert_ne!(res.status(), StatusCode::OK);
}

#[tokio::test]
async fn the_node_editor_draws_a_planned_project_and_sees_the_next_change() {
    let h = harness();
    let admin = login(&h, "admin@ses.test", "admin password 1").await;
    let token = admin["tokens"]["access"].as_str().unwrap().to_string();
    let (status, decls) = call(&h, Method::GET, "/api/graph/declarations", Some(&token), None).await;
    assert_eq!(status, StatusCode::OK, "{decls}");
    assert_eq!(decls["suites"], json!(["drafting", "analysis", "planning"]));
    assert_eq!(decls["axes"][0]["id"], "suite");

    let (_, templates) = call(&h, Method::GET, "/api/plan/templates", Some(&token), None).await;
    let wood = templates[0]["id"].as_str().unwrap();
    let (_, client) = call(&h, Method::POST, "/api/project/clients", Some(&token), Some(json!({ "name": "Heritage Homes", "code": "HH" }))).await;
    let (status, plan) = call(
        &h,
        Method::POST,
        "/api/plan/projects",
        Some(&token),
        Some(json!({
            "project": { "code": "HH102", "name": "Graph job", "client": client["id"], "category": "Wood" },
            "template": wood,
            "start": "2027-01-04",
            "leads": []
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{plan}");
    let pid = plan["project"]["id"].as_str().unwrap().to_string();
    let tasks = plan["tasks"].as_array().unwrap().len();
    let tid = plan["tasks"][0]["id"].as_str().unwrap().to_string();

    let ask = json!({ "axes": { "x": "schedule", "y": "task_status", "plane": "suite" } });
    let path = format!("/api/graph/projects/{pid}/scene");
    let (status, reply) = call(&h, Method::POST, &path, Some(&token), Some(ask.clone())).await;
    assert_eq!(status, StatusCode::OK, "{reply}");
    let cards = reply["scene"]["cards"].as_array().unwrap();
    assert_eq!(cards.len(), tasks, "{reply}");
    assert!(!reply["scene"]["wires"].as_array().unwrap().is_empty(), "tasks depend on tasks");
    assert_eq!(reply["missing"], json!([]), "{reply}");
    let card = |r: &Value| r["scene"]["cards"].as_array().unwrap().iter().find(|c| c["node"] == tid.as_str()).unwrap()["badge"]["text"].clone();
    assert_eq!(card(&reply), "To do");

    // One node and what it is linked to, read from its side (the drafting
    // window's right click asks this way).
    let around = format!("/api/graph/projects/{pid}/around/{tid}");
    let (status, near) = call(&h, Method::GET, &around, Some(&token), None).await;
    assert_eq!(status, StatusCode::OK, "{near}");
    assert_eq!(near["node"], json!(tid));
    assert_eq!(near["info"]["suite"], "planning");
    assert!(!near["links"].as_array().unwrap().is_empty(), "a task depends or is depended on: {near}");
    let l = &near["links"][0];
    assert!(l["label"].is_string() && l["outgoing"].is_boolean() && l["other"]["info"]["title"].is_string(), "{l}");

    let (status, _) = call(&h, Method::PATCH, &format!("/api/plan/tasks/{tid}"), Some(&token), Some(json!({ "stage": "done" }))).await;
    assert_eq!(status, StatusCode::OK);
    let (_, reply) = call(&h, Method::POST, &path, Some(&token), Some(ask.clone())).await;
    assert_eq!(card(&reply), "Done");

    // The view is kept by name and comes back the same.
    let views = format!("/api/graph/projects/{pid}/views");
    let view = json!({ "name": "Schedule", "request": ask, "cut": { "cut": "stacked", "tilt": 1.0 } });
    let (status, saved) = call(&h, Method::POST, &views, Some(&token), Some(view)).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["request"]["axes"]["x"], "schedule");
    let (_, list) = call(&h, Method::GET, &views, Some(&token), None).await;
    assert_eq!(list.as_array().unwrap().len(), 1, "{list}");
    let vid = saved["id"].as_str().unwrap();
    let (status, _) = call(&h, Method::DELETE, &format!("{views}/{vid}"), Some(&token), None).await;
    assert!(status.is_success());
    let (_, list) = call(&h, Method::GET, &views, Some(&token), None).await;
    assert!(list.as_array().unwrap().is_empty());
}

#[tokio::test]
async fn a_wire_drawn_in_the_node_editor_goes_through_the_owning_suite() {
    let h = harness();
    let admin = login(&h, "admin@ses.test", "admin password 1").await;
    let token = admin["tokens"]["access"].as_str().unwrap().to_string();
    let (_, templates) = call(&h, Method::GET, "/api/plan/templates", Some(&token), None).await;
    let wood = templates[0]["id"].as_str().unwrap();
    let (_, client) = call(&h, Method::POST, "/api/project/clients", Some(&token), Some(json!({ "name": "Heritage Homes", "code": "HH" }))).await;
    let (_, plan) = call(
        &h,
        Method::POST,
        "/api/plan/projects",
        Some(&token),
        Some(json!({
            "project": { "code": "HH103", "name": "Wired job", "client": client["id"], "category": "Wood" },
            "template": wood,
            "start": "2027-01-04",
            "leads": []
        })),
    )
    .await;
    let pid = plan["project"]["id"].as_str().unwrap().to_string();
    let tasks = plan["tasks"].as_array().unwrap();
    // Two tasks with no order between them yet.
    let free = tasks
        .iter()
        .find(|t| t["depends_on"].as_array().unwrap().is_empty() && t["id"] != tasks[0]["id"])
        .unwrap_or(&tasks[tasks.len() - 1]);
    let (a, b) = (tasks[0]["id"].as_str().unwrap(), free["id"].as_str().unwrap());

    let (status, offers) = call(&h, Method::POST, &format!("/api/graph/projects/{pid}/offers"), Some(&token), Some(json!({ "from": a, "to": b }))).await;
    assert_eq!(status, StatusCode::OK, "{offers}");
    let kinds: Vec<&str> = offers.as_array().unwrap().iter().filter_map(|d| d["kind"].as_str()).collect();
    assert!(kinds.contains(&"plan.depends"), "{offers}");
    assert!(!kinds.contains(&"work.about"), "a task is about drafting or analysis, not a task: {offers}");

    // Someone not on the project cannot draw.
    let (_, _) = call(&h, Method::POST, "/api/people", Some(&token), Some(json!({ "name": "Rae", "email": "rae@ses.test", "password": "rae password 12", "roles": ["engineer"] }))).await;
    let rae = login(&h, "rae@ses.test", "rae password 12").await;
    let rae_token = rae["tokens"]["access"].as_str().unwrap().to_string();
    let drawn = json!({ "kind": "plan.depends", "from": a, "to": b });
    let (status, _) = call(&h, Method::POST, &format!("/api/graph/projects/{pid}/links"), Some(&rae_token), Some(drawn.clone())).await;
    assert!(status == StatusCode::FORBIDDEN || status == StatusCode::NOT_FOUND, "{status}");
    // An undeclared kind is refused.
    let (status, _) = call(&h, Method::POST, &format!("/api/graph/projects/{pid}/links"), Some(&token), Some(json!({ "kind": "invoice.bills", "from": a, "to": b }))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, body) = call(&h, Method::POST, &format!("/api/graph/projects/{pid}/links"), Some(&token), Some(drawn)).await;
    assert!(status.is_success(), "{status} {body}");
    let (_, plan) = call(&h, Method::GET, &format!("/api/plan/projects/{pid}"), Some(&token), None).await;
    let after = plan["tasks"].as_array().unwrap().iter().find(|t| t["id"] == b).unwrap();
    assert!(after["depends_on"].as_array().unwrap().iter().any(|d| d == a), "{after}");
}

#[tokio::test]
async fn a_contact_edit_reaches_the_feed_from_the_ledger() {
    let h = harness();
    let admin = login(&h, "admin@ses.test", "admin password 1").await;
    let t = admin["tokens"]["access"].as_str().unwrap().to_string();
    let (status, client) = call(&h, Method::POST, "/api/project/clients", Some(&t), Some(json!({ "name": "Acme", "email": "", "notes": "" }))).await;
    assert!(status.is_success(), "{status} {client}");
    let id = client["id"].as_str().unwrap().to_string();
    let (_, start) = call(&h, Method::GET, "/api/changes", Some(&t), None).await;
    let cursor = start["cursor"].as_str().unwrap().to_string();

    // No suite code announces this save: the commit itself does.
    let (status, saved) = call(
        &h,
        Method::PUT,
        &format!("/api/project/clients/{id}"),
        Some(&t),
        Some(json!({ "name": "Acme Inc", "email": "", "notes": "" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (_, feed) = call(&h, Method::GET, &format!("/api/changes?after={cursor}"), Some(&t), None).await;
    assert_eq!(feed["reset"], json!(false), "{feed}");
    let changes = feed["changes"].as_array().unwrap();
    let mine = changes
        .iter()
        .find(|c| c["key"] == json!(suite_project::keys::contact(&id)))
        .unwrap_or_else(|| panic!("contact not on the feed: {feed}"));
    assert_eq!(mine["revision"], saved["version"]);
}

#[tokio::test]
async fn a_restart_keeps_the_feed_cursor() {
    let dir = tempfile::tempdir().unwrap();
    let open = |dir: &std::path::Path| {
        let graph = Arc::new(GraphDb::open(dir).unwrap());
        let blobs = Arc::new(LocalBlobs::open(dir, None).unwrap());
        let app = ses_server::build(graph, blobs, ses_server::Company::default(), false).unwrap();
        app.auth
            .ensure_admin("admin@ses.test", Some("admin password 1".into()))
            .unwrap();
        app.router
    };
    let first = Harness { router: open(dir.path()), _dir: tempfile::tempdir().unwrap() };
    let admin = login(&first, "admin@ses.test", "admin password 1").await;
    let t = admin["tokens"]["access"].as_str().unwrap().to_string();
    let (_, start) = call(&first, Method::GET, "/api/changes", Some(&t), None).await;
    let cursor = start["cursor"].as_str().unwrap().to_string();
    drop(first);

    // The server comes back on the same ledger: the screen's cursor still
    // holds, and a save made after the restart reaches it.
    let again = Harness { router: open(dir.path()), _dir: dir };
    let admin = login(&again, "admin@ses.test", "admin password 1").await;
    let t = admin["tokens"]["access"].as_str().unwrap().to_string();
    let (status, client) = call(&again, Method::POST, "/api/project/clients", Some(&t), Some(json!({ "name": "Acme", "email": "", "notes": "" }))).await;
    assert!(status.is_success(), "{status} {client}");
    let id = client["id"].as_str().unwrap().to_string();
    let (_, feed) = call(&again, Method::GET, &format!("/api/changes?after={cursor}"), Some(&t), None).await;
    assert_eq!(feed["reset"], json!(false), "{feed}");
    assert!(
        feed["changes"].as_array().unwrap().iter().any(|c| c["key"] == json!(suite_project::keys::contact(&id))),
        "{feed}"
    );
}

#[tokio::test]
async fn people_hear_only_of_documents_they_may_open() {
    let h = harness();
    let admin = login(&h, "admin@ses.test", "admin password 1").await;
    let token = admin["tokens"]["access"].as_str().unwrap().to_string();
    let (_, templates) = call(&h, Method::GET, "/api/plan/templates", Some(&token), None).await;
    let wood = templates[0]["id"].as_str().unwrap();
    let (_, client) = call(&h, Method::POST, "/api/project/clients", Some(&token), Some(json!({ "name": "Heritage Homes", "code": "HH" }))).await;
    let (_, plan) = call(
        &h,
        Method::POST,
        "/api/plan/projects",
        Some(&token),
        Some(json!({
            "project": { "code": "HH104", "name": "Private job", "client": client["id"], "category": "Wood" },
            "template": wood,
            "start": "2027-01-04",
            "leads": []
        })),
    )
    .await;
    let pid = plan["project"]["id"].as_str().unwrap().to_string();
    let (_, _) = call(&h, Method::POST, "/api/people", Some(&token), Some(json!({ "name": "Rae", "email": "rae@ses.test", "password": "rae password 12", "roles": ["engineer"] }))).await;
    let rae = login(&h, "rae@ses.test", "rae password 12").await;
    let rae_token = rae["tokens"]["access"].as_str().unwrap().to_string();

    let cursor = |t: String| {
        let h = &h;
        async move {
            let (_, start) = call(h, Method::GET, "/api/changes", Some(&t), None).await;
            start["cursor"].as_str().unwrap().to_string()
        }
    };
    let (mine, hers) = (cursor(token.clone()).await, cursor(rae_token.clone()).await);

    // A view of the project (project-only) and a new contact (office-wide).
    let view = json!({ "name": "Schedule", "request": { "axes": { "x": "schedule" } }, "cut": { "cut": "stacked", "tilt": 1.0 } });
    let (status, saved) = call(&h, Method::POST, &format!("/api/graph/projects/{pid}/views"), Some(&token), Some(view)).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (status, acme) = call(&h, Method::POST, "/api/project/clients", Some(&token), Some(json!({ "name": "Acme", "email": "", "notes": "" }))).await;
    assert!(status.is_success(), "{acme}");

    let keys = |feed: &Value| -> Vec<String> {
        assert_eq!(feed["reset"], json!(false), "{feed}");
        feed["changes"].as_array().unwrap().iter().map(|c| c["key"].as_str().unwrap().to_string()).collect()
    };
    let view_key = ses_graphview::views::key(&pid);
    let contact = suite_project::keys::contact(acme["id"].as_str().unwrap());
    let (_, feed) = call(&h, Method::GET, &format!("/api/changes?after={mine}"), Some(&token), None).await;
    let heard = keys(&feed);
    assert!(heard.contains(&view_key) && heard.contains(&contact), "{feed}");
    let (_, feed) = call(&h, Method::GET, &format!("/api/changes?after={hers}"), Some(&rae_token), None).await;
    let heard = keys(&feed);
    assert!(heard.contains(&contact), "an office contact is everyone's: {feed}");
    assert!(heard.iter().all(|k| !k.contains(&pid)), "nothing of a project Rae is not on: {feed}");
}

/// Time approved in the project suite proves a step, which finishes itself
/// and has billing prepare a draft: three suites, none naming another.
#[tokio::test(flavor = "multi_thread")]
async fn a_workflow_reaches_from_approved_time_to_a_draft_invoice() {
    let h = harness();
    let admin = login(&h, "admin@ses.test", "admin password 1").await;
    let token = admin["tokens"]["access"].as_str().unwrap().to_string();
    let t = Some(token.as_str());

    let (_, catalog) = call(&h, Method::GET, "/api/plan/catalog", t, None).await;
    let signals: Vec<&str> = catalog["signals"].as_array().unwrap().iter().map(|s| s["id"].as_str().unwrap()).collect();
    assert_eq!(signals, [
        "analysis.issued", "analysis.passes", "library.filed", "time.approved", "invoice.issued", "invoice.paid",
    ]);

    let (status, template) = call(&h, Method::POST, "/api/plan/templates", t, Some(json!({
        "name": "Close out", "phases": [{ "key": "p", "name": "Close" }],
        "tasks": [{
            "key": "close", "name": "Close the job", "phase": "p", "department": "Office",
            "rule": {
                "done_when": [{ "signal": "time.approved" }],
                "then": [{ "at": "proven", "ask": "plan.finish" }, { "at": "done", "ask": "invoice.draft" }]
            }
        }]
    }))).await;
    assert_eq!(status, StatusCode::CREATED, "{template}");
    let (_, client) = call(&h, Method::POST, "/api/project/clients", t, Some(json!({ "name": "Peak", "code": "PK" }))).await;
    let (status, plan) = call(&h, Method::POST, "/api/plan/projects", t, Some(json!({
        "project": { "code": "PK1", "name": "Beam", "client": client["id"] }, "template": template["id"]
    }))).await;
    assert_eq!(status, StatusCode::CREATED, "{plan}");
    let pid = plan["project"]["id"].as_str().unwrap().to_string();
    assert_eq!(plan["tasks"][0]["flow"]["needs"][0]["says"], "no time recorded yet");
    let (status, _) = call(&h, Method::PUT, &format!("/api/invoice/projects/{pid}/rate"), t, Some(json!({ "hourly_rate": "100.00" }))).await;
    assert_eq!(status, StatusCode::OK);

    let (_, entry) = call(&h, Method::POST, "/api/project/time", t, Some(json!({
        "task": plan["tasks"][0]["id"], "date": "2026-01-05", "minutes": 60, "billable": true
    }))).await;
    let eid = entry["id"].as_str().unwrap();
    call(&h, Method::POST, &format!("/api/project/time/{eid}/submit"), t, Some(json!({}))).await;
    call(&h, Method::POST, &format!("/api/project/time/{eid}/approve"), t, Some(json!({}))).await;

    for _ in 0..100 {
        let (_, invoices) = call(&h, Method::GET, &format!("/api/invoice/invoices?project={pid}"), t, None).await;
        if let Some(draft) = invoices.as_array().and_then(|a| a.first()) {
            assert_eq!(draft["status"], "draft");
            assert_eq!(draft["total"], "100.00");
            // The answer is written on the card just after the draft is.
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            let (_, plan) = call(&h, Method::GET, &format!("/api/plan/projects/{pid}"), t, None).await;
            assert_eq!(plan["tasks"][0]["stage"], "done");
            // Its words only: a time in milliseconds can have a 100 in it.
            let log: Vec<&str> = plan["tasks"][0]["flow"]["log"].as_array().unwrap().iter().filter_map(|l| l["says"].as_str()).collect();
            let log = log.join("; ");
            assert!(log.contains("Draft invoice prepared") && !log.contains("100"), "{log}");
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    panic!("no draft was prepared");
}

/// ADR 0143: a holdown's uplift is its wall's shear wall check's, with the
/// walls stacked above; it is known only when every part is.
#[tokio::test]
async fn a_shear_wall_check_fills_in_the_uplift_at_its_holdowns() {
    let h = harness();
    let admin = login(&h, "admin@ses.test", "admin password 1").await;
    let token = admin["tokens"]["access"].as_str().unwrap().to_string();
    let send = async |method: Method, path: String, body: Option<Value>| {
        let (status, v) = call(&h, method, &path, Some(&token), body).await;
        assert!(status.is_success(), "{path}: {status} {v}");
        v
    };
    let client = send(Method::POST, "/api/project/clients".into(), Some(json!({ "name": "Homes", "code": "HM" }))).await;
    let new = |code: &str| json!({ "code": code, "name": "House", "description": "", "client": client["id"] });
    let project = send(Method::POST, "/api/project/projects".into(), Some(new("2027-101"))).await;
    let other = send(Method::POST, "/api/project/projects".into(), Some(new("2027-102"))).await;
    let base = format!("/api/draft/projects/{}/drawn", project["id"].as_str().unwrap());

    // Two stories on a stem wall, strapped at each wall's foot.
    let mut d = send(Method::GET, base.clone(), None).await;
    for (name, el) in [("Base", -24.0), ("One", 0.0), ("Top", 109.125), ("Two", 121.71875)] {
        d = send(Method::POST, format!("{base}/levels"), Some(json!({ "revision": d["revision"], "name": name, "elevation_in": el }))).await;
    }
    let line = json!([[0.0, 0.0], [144.0, 0.0]]);
    let area = json!([[0.0, 0.0], [144.0, 0.0], [144.0, 96.0], [0.0, 96.0]]);
    let mut walls = Vec::new();
    for (proto, level, points) in [
        ("footing/stem-8", "Base", &line),
        ("wall/wood-2x6-16", "One", &line),
        ("floor/wood-diaphragm", "Top", &area),
        ("wall/wood-2x6-16", "Two", &line),
    ] {
        let on = d["levels"].as_array().unwrap().iter().find(|l| l["name"] == level).unwrap()["id"].clone();
        let body = json!({ "revision": d["revision"], "proto": proto, "on": on, "outline": points == &area, "points": points });
        d = send(Method::POST, format!("{base}/draw"), Some(body)).await;
        if proto.starts_with("wall/") {
            walls.push(d["things"].as_array().unwrap().iter().find(|t| t["on"] == on).unwrap()["id"].as_str().unwrap().to_string());
        }
    }
    for detail in ["connection/wall-on-footing-straps", "connection/wall-on-floor-straps"] {
        let fits = |j: &&Value| j["connected"].is_null() && j["details"].as_array().unwrap().iter().any(|o| o["proto"] == detail);
        let j = d["junctions"].as_array().unwrap().iter().find(fits).unwrap().clone();
        let body = json!({ "revision": d["revision"], "detail": detail, "a": j["a"], "a_port": j["a_port"], "b": j["b"], "b_port": j["b_port"] });
        d = send(Method::POST, format!("{base}/connect"), Some(body)).await;
    }
    let at = |d: &Value, param: &str| d["hardware"].as_array().unwrap().iter().find(|h| h["param"] == param).unwrap().clone();
    let near = |v: &Value, want: f64| assert!((v.as_f64().unwrap_or(f64::NAN) - want).abs() < 0.5, "{v} is not {want}");
    let low = at(&d, "cast_strap");
    assert!(low["uplift"]["checked_lb"].is_null());
    assert_eq!(low["uplift"]["from"].as_array().unwrap().len(), 2, "{low}");

    // A started sheet reads the wall's size and has no loads to go by.
    d = send(Method::POST, format!("{base}/things/{}/wall-check", walls[0]), Some(json!({ "sheet": null }))).await;
    let part = at(&d, "cast_strap")["uplift"]["from"][0].clone();
    assert!(part["lb"].is_null() && part["says"][0].as_str().unwrap().contains("no wind or seismic load"), "{part}");
    let load = async |sheet: &Value, wind: f64| {
        let path = format!("/api/calc/nodes/{}", sheet.as_str().unwrap());
        let mut c = send(Method::GET, path.clone(), None).await;
        assert_eq!(c["input"]["length_ft"], 12.0);
        near(&c["input"]["height_ft"], 9.09375);
        c["input"]["wind_lb"] = json!(wind);
        send(Method::PUT, format!("{path}?version={}", c["revision"]), Some(json!({ "title": c["title"], "input": c["input"] }))).await;
    };
    // Overturning is on the arm from the hold-down to the far post (ADR 0150).
    let arm = 12.0 - 3.5 / 12.0;
    load(&part["sheet"], 5000.0).await;
    // The wall above is still unknown, so the total is.
    d = send(Method::GET, base.clone(), None).await;
    let low = at(&d, "cast_strap");
    near(&low["uplift"]["from"][0]["lb"], 0.6 * 5000.0 * 9.09375 / arm);
    assert!(low["uplift"]["checked_lb"].is_null(), "{low}");

    d = send(Method::POST, format!("{base}/things/{}/wall-check", walls[1]), Some(json!({ "sheet": null }))).await;
    let upper = at(&d, "floor_strap")["uplift"]["from"][0]["sheet"].clone();
    load(&upper, 2000.0).await;
    d = send(Method::GET, base.clone(), None).await;
    near(&at(&d, "floor_strap")["uplift"]["checked_lb"], 0.6 * 2000.0 * 9.09375 / arm);
    // Both stories, and the upper one's shear over the depth of the floor.
    let low = at(&d, "cast_strap");
    near(&low["uplift"]["checked_lb"], 0.6 * 7000.0 * 9.09375 / arm + 100.0 * (121.71875 / 12.0 - 9.09375));
    assert_eq!(low["wrong"], json!([]), "{low}");

    // More than the strap holds is said.
    load(&upper, 6000.0).await;
    d = send(Method::GET, base.clone(), None).await;
    assert!(at(&d, "cast_strap")["wrong"][0].as_str().unwrap().contains("is asked of it"));

    // A typed number is the one used, and a low one is said.
    let conn = at(&d, "cast_strap")["connection"].as_str().unwrap().to_string();
    let set = json!({ "revision": d["revision"], "set": [["uplift", "3000 lb"]] });
    d = send(Method::POST, format!("{base}/things/{conn}/values"), Some(set)).await;
    let low = at(&d, "cast_strap");
    assert_eq!((low["uplift"]["typed_lb"].as_f64(), low["wrong"].as_array().unwrap().len()), (Some(3000.0), 1), "{low}");
    assert!(low["wrong"][0].as_str().unwrap().contains("is typed"), "{low}");

    // The sheet is taken off the wall and given back; the sheet is kept.
    let of_upper = |off: bool| Some(json!({ "sheet": upper, "off": off }));
    let wall = format!("{base}/things/{}/wall-check", walls[1]);
    d = send(Method::POST, wall.clone(), of_upper(true)).await;
    assert!(at(&d, "floor_strap")["uplift"]["from"][0]["sheet"].is_null());
    let sheets = send(Method::GET, format!("{base}/wall-sheets"), None).await;
    let titles: std::collections::BTreeSet<_> = sheets.as_array().unwrap().iter().map(|s| s["title"].as_str().unwrap()).collect();
    assert_eq!(titles.len(), 2, "each sheet has a title of its own: {sheets}");
    d = send(Method::POST, wall.clone(), of_upper(false)).await;
    near(&at(&d, "floor_strap")["uplift"]["checked_lb"], 0.6 * 6000.0 * 9.09375 / arm);

    // Not a sheet still on the example loads, nor another project's.
    let runs = format!("/api/calc/projects/{}/nodes", other["id"].as_str().unwrap());
    let theirs = send(Method::POST, runs, Some(json!({ "method": "wood_shearwall", "title": "W9" }))).await;
    let (status, _) = call(&h, Method::POST, &wall, Some(&token), Some(json!({ "sheet": theirs["id"] }))).await;
    assert!(status.is_client_error());
    let runs = format!("/api/calc/projects/{}/nodes", project["id"].as_str().unwrap());
    let blank = send(Method::POST, runs, Some(json!({ "method": "wood_shearwall", "title": "W3" }))).await;
    send(Method::POST, wall.clone(), of_upper(true)).await;
    d = send(Method::POST, wall, Some(json!({ "sheet": blank["id"] }))).await;
    let part = at(&d, "floor_strap")["uplift"]["from"][0].clone();
    assert!(part["lb"].is_null() && part["says"][0].as_str().unwrap().contains("example loads"), "{part}");

    // The sheet's method says where they go (ADR 0162). A door in the upper
    // wall, each length beside it on its own: four straps, and the pulls
    // beside the door come down where the wall below has nothing.
    let wall = format!("{base}/things/{}/wall-check", walls[1]);
    send(Method::POST, wall, of_upper(false)).await;
    let set_method = async |method: &str, dead: f64| {
        let path = format!("/api/calc/nodes/{}", upper.as_str().unwrap());
        let mut c = send(Method::GET, path.clone(), None).await;
        // Only lengths that stand alone may have an opening the wall's height.
        let (sill, tall) = if method == "segmented" { (0.0, c["input"]["height_ft"].clone()) } else { (3.0, json!(4.0)) };
        let hole = json!({ "x_ft": 4.0, "width_ft": 3.0, "sill_ft": sill, "height_ft": tall });
        (c["input"]["method"], c["input"]["openings"]) = (json!(method), json!([hole]));
        (c["input"]["wind_lb"], c["input"]["dead_plf"]) = (json!(2000.0), json!(dead));
        send(Method::PUT, format!("{path}?version={}", c["revision"]), Some(json!({ "title": c["title"], "input": c["input"] }))).await;
        send(Method::GET, base.clone(), None).await
    };
    let straps = async |d: &Value| {
        let conn = at(d, "floor_strap")["connection"].clone();
        let scene = send(Method::GET, format!("{base}/scene"), None).await;
        scene["nodes"].as_array().unwrap().iter().find(|n| n["key"] == conn).unwrap()["pieces"].as_array().unwrap().len()
    };
    let along = |h: &Value| h["uplift"]["places"].as_array().unwrap().iter().map(|p| p["along_in"].as_f64().unwrap()).collect::<Vec<_>>();
    d = set_method("segmented", 0.0).await;
    let high = at(&d, "floor_strap");
    assert_eq!(along(&high), [0.0, 48.0, 84.0, 144.0], "{high}");
    assert!(high["uplift"]["from"][0]["says"][0].as_str().unwrap().contains("1 opening and the drawing has no openings"), "{high}");
    assert_eq!(straps(&d).await, 4);
    let low = at(&d, "cast_strap");
    assert!(low["uplift"]["from"][1]["says"].to_string().contains("no holdown under it"), "{low}");

    // The same wall as one perforated or force-transfer length: its ends.
    for method in ["perforated", "force_transfer"] {
        d = set_method(method, 0.0).await;
        let high = at(&d, "floor_strap");
        assert_eq!(along(&high), [0.0, 144.0], "{high}");
        assert!(high["uplift"]["checked_lb"].as_f64().unwrap() > 0.0);
        assert_eq!(straps(&d).await, 2);
        // Force transfer also straps the window's four corners (ADR 0165).
        let upper_wall = d["things"].as_array().unwrap().iter().find(|t| t["id"] == walls[1].as_str()).unwrap().clone();
        let scene = send(Method::GET, format!("{base}/scene"), None).await;
        let drawn = |key: &str| {
            let key = format!("{}/{key}", walls[1]);
            scene["nodes"].as_array().unwrap().iter().find(|n| n["key"] == key.as_str()).map_or(0, |n| n["pieces"].as_array().unwrap().len())
        };
        if method == "force_transfer" {
            let c = &upper_wall["corners"];
            assert_eq!((drawn("straps"), drawn("blocking")), (4, 4), "{c}");
            // The floor runs back from the wall, so they are on its front.
            let key = format!("{}/straps", walls[1]);
            let node = scene["nodes"].as_array().unwrap().iter().find(|n| n["key"] == key.as_str()).unwrap();
            assert!(node["pieces"].as_array().unwrap().iter().all(|p| p["at"]["pos"]["y"].as_i64().unwrap() < 0), "{node}");
            assert_eq!(c["openings"][0]["x_in"], json!([48.0, 84.0]));
            // 4 ft and 5 ft beside it: the wider is stiffer, so it takes more
            // than its width's part (ADR 0172).
            let lb = |k: &str| c["openings"][0][k].as_f64().unwrap();
            assert!(lb("start_lb") / lb("end_lb") < 4.0 / 5.0, "{c}");
        } else {
            assert!(upper_wall["corners"].is_null() && drawn("straps") == 0);
        }
        assert!(at(&d, "cast_strap")["uplift"]["checked_lb"].is_number());
    }

    // Dead load that holds it down by itself: none.
    d = set_method("perforated", 2000.0).await;
    assert_eq!(along(&at(&d, "floor_strap")), [0.0; 0]);
    assert_eq!(straps(&d).await, 0);
}

/// ADR 0177: a door goes in a wall by one click, the wall frames itself
/// round it, and the wall's shear wall sheet has the drawn openings.
#[tokio::test]
async fn openings_are_drawn_in_walls_and_their_check_follows() {
    let h = harness();
    let admin = login(&h, "admin@ses.test", "admin password 1").await;
    let token = admin["tokens"]["access"].as_str().unwrap().to_string();
    let send = async |method: Method, path: String, body: Option<Value>| {
        let (status, v) = call(&h, method, &path, Some(&token), body).await;
        assert!(status.is_success(), "{path}: {status} {v}");
        v
    };
    let client = send(Method::POST, "/api/project/clients".into(), Some(json!({ "name": "Homes", "code": "HM" }))).await;
    let project = send(Method::POST, "/api/project/projects".into(), Some(json!({ "code": "2027-101", "name": "House", "description": "", "client": client["id"] }))).await;
    let base = format!("/api/draft/projects/{}/drawn", project["id"].as_str().unwrap());
    let mut d = send(Method::GET, base.clone(), None).await;
    d = send(Method::POST, format!("{base}/levels"), Some(json!({ "revision": d["revision"], "name": "One", "elevation_in": 0.0 }))).await;
    let level = d["levels"][0]["id"].clone();
    // Up the page, so the wall's own x is the model's y.
    let body = json!({ "revision": d["revision"], "proto": "wall/wood-2x6-16", "on": level, "outline": false, "points": [[100.0, 24.0], [100.0, 216.0]] });
    d = send(Method::POST, format!("{base}/draw"), Some(body)).await;
    let wall = d["things"][0]["id"].as_str().unwrap().to_string();
    let bare = d["things"][0]["members"].as_u64().unwrap();
    let check = format!("{base}/things/{wall}/wall-check");
    d = send(Method::POST, check.clone(), Some(json!({ "sheet": null }))).await;
    let of = |d: &Value, id: &str| d["things"].as_array().unwrap().iter().find(|t| t["id"] == id).unwrap().clone();
    let sheet = of(&d, &wall)["check"]["sheet"].as_str().unwrap().to_string();
    let path = format!("/api/calc/nodes/{sheet}");
    let c = send(Method::GET, path.clone(), None).await;
    assert_eq!(c["input"]["openings"], json!([]));

    // A click on the wall's face, 6 ft along and well up from the floor:
    // the plane's zero is on that face, u along the wall.
    let q = |inches: f64| (inches * 16_256.0) as i64;
    let put = async |d: &Value, proto: &str, on: &str, along: f64| {
        let plane = json!({ "zero": { "x": q(94.0), "y": q(24.0), "z": q(0.0) }, "u": [0.0, 1.0, 0.0], "v": [0.0, 0.0, 1.0] });
        let body = json!({ "revision": d["revision"], "proto": proto, "on": on, "outline": false, "points": [[along, 60.0]], "plane": plane });
        call(&h, Method::POST, &format!("{base}/draw"), Some(&token), Some(body)).await
    };
    let (status, now) = put(&d, "opening/door-3068", &wall, 67.0).await;
    assert!(status.is_success(), "{now}");
    d = now;
    let door = d["things"].as_array().unwrap().iter().find(|t| t["kind"] == "filler/door").unwrap()["id"].as_str().unwrap().to_string();
    assert_eq!(of(&d, &wall)["flags"].as_array().unwrap().iter().filter(|f| f.as_str().unwrap().contains("Door")).count(), 0);
    assert_ne!(of(&d, &wall)["members"].as_u64().unwrap(), bare);
    // The sheet has it already, from the wall's start and bottom.
    let openings = async || send(Method::GET, path.clone(), None).await;
    let near = |v: &Value, want: f64| assert!((v.as_f64().unwrap_or(f64::NAN) - want).abs() < 1e-3, "{v} is not {want}");
    let c = openings().await;
    assert_eq!((c["input"]["openings"].as_array().unwrap().len(), c["stale"].as_bool()), (1, Some(false)), "{c}");
    near(&c["input"]["openings"][0]["x_ft"], 4.0);
    near(&c["input"]["openings"][0]["width_ft"], 38.0 / 12.0);
    near(&c["input"]["openings"][0]["height_ft"], 82.5 / 12.0);

    // Not on a level, not over the door; a window beside it, clicked by the
    // door that is already there.
    let (status, why) = put(&d, "opening/window-4040", level.as_str().unwrap(), 67.0).await;
    assert!(status.is_client_error() && why.to_string().contains("Click on a wall"), "{why}");
    let (status, why) = put(&d, "opening/window-4040", &wall, 80.0).await;
    assert!(status.is_client_error() && why.to_string().contains("overlap"), "{why}");
    let (status, now) = put(&d, "opening/window-4040", &door, 144.0).await;
    assert!(status.is_success(), "{now}");
    d = now;
    let window = d["things"].as_array().unwrap().iter().find(|t| t["kind"] == "filler/window").unwrap()["id"].as_str().unwrap().to_string();
    let c = openings().await;
    assert_eq!(c["input"]["openings"].as_array().unwrap().len(), 2);
    near(&c["input"]["openings"][1]["sill_ft"], 34.5 / 12.0);

    // Moved and sized: by a place, by a value, by a handle.
    d = send(Method::POST, format!("{base}/things/{window}/place"), Some(json!({ "revision": d["revision"], "at_in": [126.0, 84.0] }))).await;
    let c = openings().await;
    near(&c["input"]["openings"][1]["x_ft"], 10.5);
    near(&c["input"]["openings"][1]["sill_ft"], 3.0);
    d = send(Method::POST, format!("{base}/things/{window}/values"), Some(json!({ "revision": d["revision"], "set": [["height", "3'-0\""]] }))).await;
    let c = openings().await;
    near(&c["input"]["openings"][1]["sill_ft"], 3.0);
    near(&c["input"]["openings"][1]["height_ft"], 3.0);
    let end = of(&d, &window)["handles"].as_array().unwrap().iter().find(|h| h["name"] == "end").unwrap()["at_in"].clone();
    let to = json!([end[0], end[1].as_f64().unwrap() + 6.0, end[2]]);
    d = send(Method::POST, format!("{base}/things/{window}/handle"), Some(json!({ "revision": d["revision"], "handle": "end", "to_in": to }))).await;
    near(&openings().await["input"]["openings"][1]["width_ft"], 4.5);

    // The wall made 2 ft longer at its start: the doors stay where they are.
    let start = of(&d, &wall)["handles"].as_array().unwrap().iter().find(|h| h["name"] == "start").unwrap()["at_in"].clone();
    let to = json!([start[0], start[1].as_f64().unwrap() - 24.0, start[2]]);
    d = send(Method::POST, format!("{base}/things/{wall}/handle"), Some(json!({ "revision": d["revision"], "handle": "start", "to_in": to }))).await;
    let c = openings().await;
    near(&c["input"]["length_ft"], 18.0);
    near(&c["input"]["openings"][0]["x_ft"], 6.0);
    near(&c["input"]["openings"][1]["x_ft"], 12.5);

    // The scene cuts the wall at each, and shows the opening itself.
    let scene = send(Method::GET, format!("{base}/scene"), None).await;
    let node = |key: &str| scene["nodes"].as_array().unwrap().iter().find(|n| n["key"] == key).unwrap().clone();
    assert_eq!(node(&wall)["pieces"].as_array().unwrap().iter().filter(|p| p["cut"] == true).count(), 2);
    assert_eq!(node(&door)["pieces"].as_array().unwrap().len(), 1);

    // Taken out, and back: the sheet goes along each time.
    d = send(Method::POST, format!("{base}/things/{door}/delete"), Some(json!({ "revision": d["revision"] }))).await;
    assert!(d["things"].as_array().unwrap().iter().all(|t| t["id"] != door.as_str()));
    assert_eq!(openings().await["input"]["openings"].as_array().unwrap().len(), 1);
    send(Method::POST, format!("{base}/undo"), None).await;
    assert_eq!(openings().await["input"]["openings"].as_array().unwrap().len(), 2);

    // A sheet with openings of its own is told, and takes the drawing's.
    let runs = format!("/api/calc/projects/{}/nodes", project["id"].as_str().unwrap());
    let own = send(Method::POST, runs, Some(json!({ "method": "wood_shearwall", "title": "By hand" }))).await["id"].clone();
    send(Method::POST, check.clone(), Some(json!({ "sheet": sheet, "off": true }))).await;
    d = send(Method::POST, check.clone(), Some(json!({ "sheet": own }))).await;
    let part = of(&d, &wall)["check"].clone();
    assert!(part["follow"] == true && part["says"].to_string().contains("the drawing has 2 openings"), "{part}");
    d = send(Method::POST, check, Some(json!({ "sheet": own, "follow": true }))).await;
    assert_eq!(of(&d, &wall)["check"]["follow"], false);
    let c = send(Method::GET, format!("/api/calc/nodes/{}", own.as_str().unwrap()), None).await;
    near(&c["input"]["length_ft"], 18.0);
    assert_eq!(c["input"]["openings"].as_array().unwrap().len(), 2);
}

/// ADR 0180: an engineer verifies what is drawn in the 3D window. It joins
/// its system, its analysis sheet starts and sizes it, members that repeat
/// share a sheet, and the 3D drawing and the sheet show the size.
#[tokio::test]
async fn verifying_a_drawn_thing_sizes_it_on_the_drawings() {
    let h = harness();
    let admin = login(&h, "admin@ses.test", "admin password 1").await;
    let token = admin["tokens"]["access"].as_str().unwrap().to_string();
    let send = async |method: Method, path: String, body: Option<Value>| {
        let (status, v) = call(&h, method, &path, Some(&token), body).await;
        assert!(status.is_success(), "{path}: {status} {v}");
        v
    };
    let client = send(Method::POST, "/api/project/clients".into(), Some(json!({ "name": "Homes", "code": "HM" }))).await;
    let project = send(Method::POST, "/api/project/projects".into(), Some(json!({ "code": "2027-101", "name": "House", "description": "", "client": client["id"] }))).await;
    let project = project["id"].as_str().unwrap();
    let criteria = format!("/api/analysis/projects/{project}/criteria");
    let dto = send(Method::GET, criteria.clone(), None).await;
    let mut c = dto["criteria"].clone();
    let surface = |id: &str, kind: &str, occupancy: &str| json!({ "id": id, "name": id, "kind": kind, "dead_psf": 15.0, "occupancy": occupancy, "live_override_psf": null, "serves": null });
    c["surfaces"] = json!([surface("roof", "roof", "ordinary_roof"), surface("floor", "floor", "dwelling_other"), surface("wall", "wall", "no_live")]);
    send(Method::PUT, criteria, Some(json!({ "expected_revision": c["revision"].as_u64().unwrap_or(0), "criteria": c }))).await;

    let base = format!("/api/draft/projects/{project}/drawn");
    let q = |inches: f64| (inches * 16_256.0) as i64;
    let draw = async |d: &Value, proto: &str, points: Value, z: f64| {
        let plane = json!({ "zero": { "x": 0, "y": 0, "z": q(z) }, "u": [1.0, 0.0, 0.0], "v": [0.0, 1.0, 0.0] });
        let had: Vec<String> = d["things"].as_array().unwrap().iter().map(|t| t["id"].as_str().unwrap().to_string()).collect();
        let body = json!({ "revision": d["revision"], "proto": proto, "on": "", "outline": proto.ends_with("floor"), "points": points, "plane": plane });
        let d = send(Method::POST, format!("{base}/draw"), Some(body)).await;
        let new = d["things"].as_array().unwrap().iter().map(|t| t["id"].as_str().unwrap().to_string()).find(|t| !had.contains(t)).unwrap();
        (d, new)
    };
    let of = |d: &Value, id: &str| d["things"].as_array().unwrap().iter().find(|t| t["id"] == id).unwrap().clone();
    let verify = async |d: &Value, id: &str| send(Method::POST, format!("{base}/things/{id}/verify"), Some(json!({ "revision": d["revision"], "on": true }))).await;
    let sheets = async || send(Method::GET, format!("/api/calc/projects/{project}/nodes"), None).await.as_array().unwrap().iter().filter(|c| !c["title"].as_str().unwrap().contains("criteria")).cloned().collect::<Vec<_>>();
    let half = async |id: &str| {
        let scene = send(Method::GET, format!("{base}/scene"), None).await;
        let node = scene["nodes"].as_array().unwrap().iter().find(|n| n["key"] == id).unwrap().clone();
        let mut h: Vec<f64> = node["pieces"][0]["prim"]["Box"]["half"].as_array().unwrap_or_else(|| panic!("{node}")).iter().map(|v| v.as_f64().unwrap() / 16_256.0 * 2.0).collect();
        h.sort_by(f64::total_cmp);
        h
    };

    // A floor on a beam on two posts.
    let d = send(Method::GET, base.clone(), None).await;
    let (d, p1) = draw(&d, "generic/column", json!([[0.0, 0.0]]), 0.0).await;
    let (d, p2) = draw(&d, "generic/column", json!([[0.0, 144.0]]), 0.0).await;
    let (d, beam) = draw(&d, "generic/beam", json!([[0.0, 0.0], [0.0, 144.0]]), 108.0).await;
    let (d, _) = draw(&d, "generic/floor", json!([[-48.0, 0.0], [48.0, 0.0], [48.0, 144.0], [-48.0, 144.0]]), 119.875).await;
    let before = half(&beam).await;
    let d = verify(&d, &beam).await;
    let t = of(&d, &beam);
    assert_eq!(t["systems"], json!(["bearing"]), "{t}");
    let s = &t["verified"]["sheets"][0];
    assert_eq!((&t["verified"]["again"], &s["passes"], &s["not_ready"]), (&Value::Null, &json!(true), &Value::Null), "{t} {}", d["notes"]);
    // Drawn at the size the sheet settled on.
    let (b, deep) = (s["section_in"][0].as_f64().unwrap(), s["section_in"][1].as_f64().unwrap());
    let now = half(&beam).await;
    assert!((now[0] - b).abs() < 0.01 && (now[1] - deep).abs() < 0.01 && now != before, "{now:?} {b} x {deep}");
    let svg = {
        let req = Request::builder().uri(format!("{base}/sheet.svg")).header("authorization", format!("Bearer {token}")).body(Body::empty()).unwrap();
        let r = h.router.clone().oneshot(req).await.unwrap();
        String::from_utf8(r.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap().replace("&quot;", "\"")
    };
    // Its notes wrap, so each word of the size is looked for by itself.
    assert!(s["size"].as_str().unwrap().split(' ').all(|w| svg.contains(w)) && svg.contains("(works)"), "{svg}");

    // The posts carry the same: one sheet for both, the smallest that works.
    let d = verify(&d, &p1).await;
    let d = verify(&d, &p2).await;
    let (a, b) = (of(&d, &p1)["verified"]["sheets"][0].clone(), of(&d, &p2)["verified"]["sheets"][0].clone());
    assert_eq!((&a["sheet"], &a["passes"]), (&b["sheet"], &json!(true)), "{}", d["notes"]);
    assert_eq!(sheets().await.len(), 2, "one for the beam, one for the posts");
    let post = send(Method::GET, format!("/api/calc/nodes/{}", a["sheet"].as_str().unwrap()), None).await;
    assert_eq!(post["input"]["follow"], json!(true));

    // Another size, from the window: the sheet keeps it and both posts take it.
    let offered = send(Method::GET, format!("{base}/things/{p1}/size"), None).await;
    assert_eq!((&offered["pieces"], &offered["follows"]), (&json!(2), &json!(true)));
    let d = send(Method::POST, format!("{base}/things/{p1}/size"), Some(json!({ "size": "6x6 DF-L No.2" }))).await;
    assert_eq!(of(&d, &p2)["verified"]["sheets"][0]["size"], "6x6 DF-L No.2");
    assert!((half(&p2).await[0] - 5.5).abs() < 0.01);
    let d = send(Method::POST, format!("{base}/things/{p1}/size"), Some(json!({ "size": null }))).await;
    assert_eq!(of(&d, &p2)["verified"]["sheets"][0]["size"], a["size"]);

    // Bearing walls: two alike share a stud sheet, which waits for its wind;
    // a window and a narrower one that a 2x6 header holds over share theirs.
    let (d, wa) = draw(&d, "wall/wood-2x6-16", json!([[400.0, 0.0], [400.0, 192.0]]), 0.0).await;
    let (d, wb) = draw(&d, "wall/wood-2x6-16", json!([[592.0, 0.0], [592.0, 192.0]]), 0.0).await;
    let top = 109.125;
    let (d, _) = draw(&d, "generic/floor", json!([[396.0, 0.0], [596.0, 0.0], [596.0, 192.0], [396.0, 192.0]]), top).await;
    let window = async |d: &Value, along: f64| {
        let plane = json!({ "zero": { "x": q(397.0), "y": 0, "z": 0 }, "u": [0.0, 1.0, 0.0], "v": [0.0, 0.0, 1.0] });
        let had = d["things"].as_array().unwrap().len();
        let d = send(Method::POST, format!("{base}/draw"), Some(json!({ "revision": d["revision"], "proto": "opening/window-4040", "on": wa, "outline": false, "points": [[along, 60.0]], "plane": plane }))).await;
        assert_eq!(d["things"].as_array().unwrap().len(), had + 1);
        d
    };
    let d = window(&d, 50.0).await;
    let d = window(&d, 140.0).await;
    let holes: Vec<String> = d["things"].as_array().unwrap().iter().filter(|t| t["kind"] == "filler/window").map(|t| t["id"].as_str().unwrap().to_string()).collect();
    let d = send(Method::POST, format!("{base}/things/{}/values", holes[1]), Some(json!({ "revision": d["revision"], "set": [["width", "3'"]] }))).await;
    let d = verify(&d, &wa).await;
    let d = verify(&d, &wb).await;
    let of_wall = |d: &Value, w: &str| of(d, w)["verified"]["sheets"].as_array().unwrap().clone();
    let studs = |v: &[Value]| v.iter().find(|s| s["opening"].is_null()).unwrap().clone();
    let (a, b) = (of_wall(&d, &wa), of_wall(&d, &wb));
    assert_eq!(studs(&a)["sheet"], studs(&b)["sheet"], "{a:?} {b:?}");
    assert!(studs(&a)["not_ready"].as_str().unwrap().contains("wind"), "{a:?}");
    // Once the building has its sizes, verifying again puts the project's
    // wind on it (ADR 0213): the most of its two parts, in zone 5.
    let url = format!("/api/analysis/projects/{project}/criteria");
    let mut c = send(Method::GET, url.clone(), None).await["criteria"].take();
    let block = |id: &str, name: &str, eave: f64| json!({ "id": id, "name": name, "length": 40.0, "width": 30.0, "eave_ft": eave, "pitch": 6.0 });
    c["building"] = json!({ "blocks": [block("low", "Garage", 10.0), block("high", "House", 28.0)] });
    send(Method::PUT, url.clone(), Some(json!({ "expected_revision": c["revision"], "criteria": c }))).await;
    let d = verify(&send(Method::GET, base.clone(), None).await, &wa).await;
    let a = of_wall(&d, &wa);
    assert!(studs(&a)["not_ready"].as_str().unwrap().contains("SDS"), "{a:?}");
    c = send(Method::GET, url.clone(), None).await["criteria"].take();
    c["seismic"] = json!({ "ss": 0.8, "s1": 0.26, "sds": 0.667, "sd1": 0.35, "sms": 1.0, "sm1": 0.52, "sdc": "D", "pgam": 0.4, "tl": 8.0, "ts": 0.5, "t0": 0.1, "request_url": "", "response_date": "" });
    send(Method::PUT, url, Some(json!({ "expected_revision": c["revision"], "criteria": c }))).await;
    let d = verify(&send(Method::GET, base.clone(), None).await, &wa).await;
    let a = of_wall(&d, &wa);
    assert_eq!((&studs(&a)["not_ready"], &studs(&a)["passes"]), (&Value::Null, &json!(true)), "{a:?}");
    assert!(d["notes"].as_array().unwrap().iter().any(|n| n.as_str().unwrap().contains("wind sheet") && n.as_str().unwrap().contains("House")), "{}", d["notes"]);
    let stud_sheet = format!("/api/calc/nodes/{}", studs(&a)["sheet"].as_str().unwrap());
    let c = send(Method::GET, stud_sheet.clone(), None).await;
    assert_eq!((&c["input"]["wind_block"], &c["input"]["wind_zone"]), (&json!("worst"), &json!("corner")));
    // A wind an engineer typed stays.
    let mut typed = c["input"].clone();
    (typed["wind_block"], typed["wind_psf"]) = (json!(""), json!(41.0));
    send(Method::PUT, stud_sheet.clone(), Some(json!({ "title": c["title"], "input": typed }))).await;
    let d = verify(&d, &wa).await;
    let c = send(Method::GET, stud_sheet, None).await;
    assert_eq!((&c["input"]["wind_block"], &c["input"]["wind_psf"]), (&json!(""), &json!(41.0)), "{}", d["notes"]);
    let headers: Vec<&Value> = a.iter().filter(|s| !s["opening"].is_null()).collect();
    assert_eq!((headers.len(), &headers[0]["passes"]), (2, &json!(true)), "{a:?}");
    let same_size = headers[0]["size"] == headers[1]["size"];
    assert!(same_size && headers[0]["sheet"] == headers[1]["sheet"], "{a:?}");
    // The one sheet is worked for the 4 ft window.
    let c = send(Method::GET, format!("/api/calc/nodes/{}", headers[0]["sheet"].as_str().unwrap()), None).await;
    assert!((c["input"]["supports"][1]["x_ft"].as_f64().unwrap() - 4.0).abs() < 0.05, "{}", c["input"]["supports"]);
    assert_eq!(sheets().await.len(), 4);

    // The narrow one made the wider: its sheet is worked for it now.
    let d = send(Method::POST, format!("{base}/things/{}/delete", holes[0]), Some(json!({ "revision": d["revision"] }))).await;
    let d = send(Method::POST, format!("{base}/undo"), None).await["revision"].as_u64().map(|r| json!({ "revision": r, "things": d["things"] })).unwrap();
    let d = send(Method::POST, format!("{base}/things/{}/values", holes[1]), Some(json!({ "revision": d["revision"], "set": [["width", "5'-6\""]] }))).await;
    let a = of_wall(&d, &wa);
    assert_eq!(of(&d, &wa)["verified"]["again"], Value::Null, "its sheets ran again with the edit");
    let headers: Vec<&Value> = a.iter().filter(|s| !s["opening"].is_null()).collect();
    assert_eq!(headers.len(), 2, "{a:?}");
    let wide = headers.iter().find(|s| s["opening"] == holes[1].as_str()).unwrap();
    let c = send(Method::GET, format!("/api/calc/nodes/{}", wide["sheet"].as_str().unwrap()), None).await;
    assert!((c["input"]["supports"][1]["x_ft"].as_f64().unwrap() - 5.5).abs() < 0.05, "{}", c["input"]["supports"]);

    // A verified thing that moves needs a new look, and is drawn as drawn.
    let mv = of(&d, &beam)["handles"].as_array().unwrap().iter().find(|h| h["name"] == "move").unwrap()["at_in"].clone();
    let to = json!([mv[0].as_f64().unwrap() + 1.0, mv[1], mv[2]]);
    let d = send(Method::POST, format!("{base}/things/{beam}/handle"), Some(json!({ "revision": d["revision"], "handle": "move", "to_in": to }))).await;
    assert!(of(&d, &beam)["verified"]["again"].as_str().unwrap().contains("moved"));
    assert_eq!(half(&beam).await, before);
    let d = verify(&d, &beam).await;
    assert_eq!(of(&d, &beam)["verified"]["again"], Value::Null, "{}", d["notes"]);
}

/// ADR 0180: a thing drawn from a PDF find and verified in the 3D window
/// gives its size to the structural set too. The beam is drawn by hand here,
/// so the link to the find is made by hand.
#[tokio::test]
async fn a_size_verified_in_the_window_is_on_the_structural_set() {
    let dir = tempfile::tempdir().unwrap();
    let graph: Arc<GraphDb> = Arc::new(GraphDb::open(dir.path()).unwrap());
    let blobs = Arc::new(LocalBlobs::open(dir.path(), None).unwrap());
    let app = ses_server::build(graph.clone(), blobs, ses_server::Company::default(), false).unwrap();
    app.auth.ensure_admin("admin@ses.test", Some("admin password 1".into())).unwrap();
    let h = Harness { router: app.router, _dir: dir };
    let admin = login(&h, "admin@ses.test", "admin password 1").await;
    let token = admin["tokens"]["access"].as_str().unwrap().to_string();
    let send = async |method: Method, path: String, body: Option<Value>| {
        let (status, v) = call(&h, method, &path, Some(&token), body).await;
        assert!(status.is_success(), "{path}: {status} {v}");
        v
    };
    let client = send(Method::POST, "/api/project/clients".into(), Some(json!({ "name": "Homes", "code": "HM" }))).await;
    let project = send(Method::POST, "/api/project/projects".into(), Some(json!({ "code": "2027-101", "name": "House", "description": "", "client": client["id"] }))).await;
    let project = project["id"].as_str().unwrap();
    let req = Request::builder().method(Method::POST).uri(format!("/api/draft/projects/{project}/scans?name=Set")).header("authorization", format!("Bearer {token}")).body(Body::from(ses_plan_read::sample::framed_set_pdf())).unwrap();
    let response = h.router.clone().oneshot(req).await.unwrap();
    let set: Value = serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    let id = set["summary"]["id"].as_str().unwrap().to_string();
    let scan = format!("/api/draft/scans/{id}");
    let mut r = send(Method::GET, format!("{scan}/review"), None).await;
    for f in r["review"]["finds"].as_array_mut().unwrap() {
        f["status"] = json!("confirmed");
    }
    let r = send(Method::PUT, format!("{scan}/review?version={}", r["revision"]), Some(r["review"].clone())).await;
    draw_set(&h, &token, project, &scan).await;
    let criteria = format!("/api/analysis/projects/{project}/criteria");
    let mut c = send(Method::GET, criteria.clone(), None).await["criteria"].clone();
    let surface = |id: &str, kind: &str, occupancy: &str| json!({ "id": id, "name": id, "kind": kind, "dead_psf": 15.0, "occupancy": occupancy, "live_override_psf": null, "serves": null });
    c["surfaces"] = json!([surface("roof", "roof", "ordinary_roof"), surface("floor", "floor", "dwelling_other"), surface("wall", "wall", "no_live")]);
    send(Method::PUT, criteria, Some(json!({ "expected_revision": c["revision"].as_u64().unwrap_or(0), "criteria": c }))).await;
    send(Method::POST, format!("{scan}/member-checks"), None).await;
    let schedule = async || {
        let sheets = send(Method::GET, format!("{scan}/sheets"), None).await;
        sheets.as_array().unwrap().iter().find(|s| s["title"] == "SCHEDULES & NOTES").unwrap()["svg"].as_str().unwrap().replace("&quot;", "\"")
    };

    // The beam, on two posts under a floor in the window.
    let base = format!("/api/draft/projects/{project}/drawn");
    let q = |inches: f64| (inches * 16_256.0) as i64;
    let mut d = send(Method::GET, base.clone(), None).await;
    for (proto, points, z) in [
        ("generic/column", json!([[0.0, 0.0]]), 0.0),
        ("generic/column", json!([[0.0, 168.0]]), 0.0),
        ("generic/beam", json!([[0.0, 0.0], [0.0, 168.0]]), 108.0),
        ("generic/floor", json!([[-48.0, 0.0], [48.0, 0.0], [48.0, 168.0], [-48.0, 168.0]]), 119.875),
    ] {
        let plane = json!({ "zero": { "x": 0, "y": 0, "z": q(z) }, "u": [1.0, 0.0, 0.0], "v": [0.0, 1.0, 0.0] });
        d = send(Method::POST, format!("{base}/draw"), Some(json!({ "revision": d["revision"], "proto": proto, "on": "", "outline": proto == "generic/floor", "points": points, "plane": plane }))).await;
    }
    let beam = d["things"].as_array().unwrap().iter().find(|t| t["name"] == "Beam").unwrap()["id"].as_str().unwrap().to_string();
    let find = r["review"]["finds"].as_array().unwrap().iter().find(|f| f["kind"] == "member/beam").unwrap()["id"].as_str().unwrap().to_string();
    let ends = vec![ses_ports::Endpoint::new("find", find.parse().unwrap()), ses_ports::Endpoint::new("thing", beam.parse().unwrap())];
    ses_ports::Graph::apply(graph.as_ref(), vec![ses_ports::Op::Link(ses_ports::NewEdge::new("scan.drawn", ends))]).unwrap();

    // Verified and given a size no one else has: the set shows it.
    let d = send(Method::POST, format!("{base}/things/{beam}/verify"), Some(json!({ "revision": d["revision"], "on": true }))).await;
    let offered = send(Method::GET, format!("{base}/things/{beam}/size"), None).await;
    let before = schedule().await;
    let size = offered["sizes"].as_array().unwrap().iter().map(|s| s["size"].as_str().unwrap().to_string()).find(|s| !before.contains(&s.to_uppercase())).unwrap();
    send(Method::POST, format!("{base}/things/{beam}/size"), Some(json!({ "size": size }))).await;
    assert!(schedule().await.contains(&size.to_uppercase()), "{size} {}", d["notes"]);
    // Taken back, its sheet still checks it, so the set still gives its size.
    let d = send(Method::GET, base.clone(), None).await;
    send(Method::POST, format!("{base}/things/{beam}/verify"), Some(json!({ "revision": d["revision"], "on": false }))).await;
    assert!(schedule().await.contains(&size.to_uppercase()));
}

/// Draw a checked set in the 3D model, which its sheets are drawn from.
async fn draw_set(h: &Harness, token: &str, project: &str, scan: &str) -> Value {
    let base = format!("/api/draft/projects/{project}/drawn");
    let (_, d) = call(h, Method::GET, &base, Some(token), None).await;
    let (status, d) = call(h, Method::POST, &format!("{base}/propose"), Some(token), Some(json!({ "revision": d["revision"], "scan": scan.rsplit('/').next().unwrap() }))).await;
    assert!(status.is_success(), "{status} {d}");
    d
}

/// Give a checked set the second copy earlier versions drew its sheets from.
fn old_copy(graph: &Arc<GraphDb>, scan: &str) {
    let project = Arc::new(suite_project::server::ProjectService::new(graph.clone()));
    let p = ses_ports::Principal { person: ses_ports::NodeRef::new(ses_ports::spaces::PERSON.id, 0), name: String::new(), email: String::new(), roles: vec![ses_ports::Role::Admin] };
    let id = scan.rsplit('/').next().unwrap().parse().unwrap();
    suite_draft::server::DraftService::new(graph.clone(), project.clone(), project).build_scan(&p, id, None).unwrap();
}
/// The sample set with `posts` and `beams` added along its beam's line (ft)
/// under the same mark, checked and built: the token, the project and the set's address.
async fn built_sample(h: &Harness, posts: &[f64], beams: &[[f64; 2]]) -> (String, String, String) {
    let admin = login(h, "admin@ses.test", "admin password 1").await;
    let token = admin["tokens"]["access"].as_str().unwrap().to_string();
    let send = async |method: Method, path: String, body: Option<Value>| {
        let (status, v) = call(h, method, &path, Some(&token), body).await;
        assert!(status.is_success(), "{path}: {status} {v}");
        v
    };
    let client = send(Method::POST, "/api/project/clients".into(), Some(json!({ "name": "Homes", "code": "HM" }))).await;
    let project = send(Method::POST, "/api/project/projects".into(), Some(json!({ "code": "2027-101", "name": "House", "description": "", "client": client["id"] }))).await;
    let project = project["id"].as_str().unwrap().to_string();
    let criteria = format!("/api/analysis/projects/{project}/criteria");
    let mut c = send(Method::GET, criteria.clone(), None).await["criteria"].clone();
    let surface = |id: &str, kind: &str, occupancy: &str| json!({ "id": id, "name": id, "kind": kind, "dead_psf": 15.0, "occupancy": occupancy, "live_override_psf": null, "serves": null });
    c["surfaces"] = json!([surface("roof", "roof", "ordinary_roof"), surface("floor", "floor", "dwelling_other"), surface("wall", "wall", "no_live")]);
    send(Method::PUT, criteria, Some(json!({ "expected_revision": c["revision"].as_u64().unwrap_or(0), "criteria": c }))).await;

    let req = Request::builder().method(Method::POST).uri(format!("/api/draft/projects/{project}/scans?name=Set")).header("authorization", format!("Bearer {token}")).body(Body::from(ses_plan_read::sample::framed_set_pdf())).unwrap();
    let response = h.router.clone().oneshot(req).await.unwrap();
    let set: Value = serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    let id = set["summary"]["id"].as_str().unwrap().to_string();
    let scan = format!("/api/draft/scans/{id}");
    // The sample's beam ends on nothing: a person adds posts, and beams that go on
    // from it, along the same line.
    let plan = set["views"].as_array().unwrap().iter().find(|v| v["title"] == "MAIN FLOOR PLAN").unwrap();
    for &x in posts {
        let shape = json!({ "shape": "rect", "x0": x - 0.23, "y0": 9.77, "x1": x + 0.23, "y1": 10.23 });
        send(Method::POST, format!("{scan}/finds"), Some(json!({ "view": plan["id"], "kind": "member/column/post", "shape": shape }))).await;
    }
    for [a, b] in beams {
        send(Method::POST, format!("{scan}/finds"), Some(json!({ "view": plan["id"], "kind": "member/beam", "shape": { "shape": "line", "a": [a, 10.0], "b": [b, 10.0], "width": 0.3 } }))).await;
    }
    let mut r = send(Method::GET, format!("{scan}/review"), None).await;
    for f in r["review"]["finds"].as_array_mut().unwrap() {
        f["status"] = json!("confirmed");
        if f["kind"] == "member/beam" {
            f["set"] = json!([["mark", "B2-2"]]);
        }
    }
    send(Method::PUT, format!("{scan}/review?version={}", r["revision"]), Some(r["review"].clone())).await;
    (token, project, scan)
}

/// ADR 0183: a set's beams, posts, framing and windows are proposed into the
/// 3D window, standing on its walls. Verified there, each is sized by the
/// loads drawn, and the structural set shows that size with nothing linked
/// by hand.
#[tokio::test]
async fn a_pdf_sets_beams_and_headers_are_verified_in_the_window() {
    let h = harness();
    let (token, project, scan) = built_sample(&h, &[3.0, 17.0], &[]).await;
    let id = scan.rsplit('/').next().unwrap();
    let send = async |method: Method, path: String, body: Option<Value>| {
        let (status, v) = call(&h, method, &path, Some(&token), body).await;
        assert!(status.is_success(), "{path}: {status} {v}");
        v
    };

    let base = format!("/api/draft/projects/{project}/drawn");
    let d = send(Method::GET, base.clone(), None).await;
    let d = send(Method::POST, format!("{base}/propose"), Some(json!({ "revision": d["revision"], "scan": id }))).await;
    let named = |d: &Value, name: &str| d["things"].as_array().unwrap().iter().find(|t| t["name"] == name).unwrap_or_else(|| panic!("no {name}: {}", d["notes"])).clone();
    let bearing = |t: &Value| t["links"].as_array().unwrap().iter().filter(|l| l["word"] == "Bears on").map(|l| l["to_name"].as_str().unwrap().to_string()).collect::<std::collections::BTreeSet<_>>();
    // The beam is on its two posts, and the roof framing on the beam and on
    // the two walls across its span, not the ones along it.
    let (beam, roof) = (named(&d, "Beam B2-2"), named(&d, "Roof T1"));
    assert_eq!(bearing(&beam), ["Column PN1", "Column PN2"].map(String::from).into());
    assert_eq!((bearing(&roof).contains("Beam B2-2"), roof["links"].as_array().unwrap().len()), (true, 3), "{roof}");
    // Proposed again, nothing is drawn twice.
    let n = d["things"].as_array().unwrap().len();
    let d = send(Method::POST, format!("{base}/propose"), Some(json!({ "revision": d["revision"], "scan": id }))).await;
    assert_eq!(d["things"].as_array().unwrap().len(), n);

    let verify = async |d: &Value, id: &Value| send(Method::POST, format!("{base}/things/{}/verify", id.as_str().unwrap()), Some(json!({ "revision": d["revision"], "on": true }))).await;
    let schedule = async || {
        let sheets = send(Method::GET, format!("{scan}/sheets"), None).await;
        sheets.as_array().unwrap().iter().find(|s| s["title"] == "SCHEDULES & NOTES").unwrap()["svg"].as_str().unwrap().replace("&quot;", "\"")
    };
    // Built but not checked, the set has no sizes. Verify the beam, both
    // posts and the wall with the window, and it has them.
    assert!(schedule().await.contains("NO CHECK LINKED"));
    let d = verify(&d, &beam["id"]).await;
    let d = verify(&d, &named(&d, "Column PN1")["id"]).await;
    let d = verify(&d, &named(&d, "Column PN2")["id"]).await;
    let window = named(&d, "Window W1.O1");
    let wall = d["things"].as_array().unwrap().iter().find(|t| t["kind"] == "wall" && t["proposed_from"] == "Set W1").unwrap()["id"].clone();
    let d = verify(&d, &wall).await;
    let sheet = |d: &Value, name: &str| named(d, name)["verified"]["sheets"][0].clone();
    let s = sheet(&d, "Beam B2-2");
    assert_eq!((&s["passes"], &s["not_ready"]), (&json!(true), &Value::Null), "{s} {}", d["notes"]);
    assert_eq!(sheet(&d, "Column PN1")["sheet"], sheet(&d, "Column PN2")["sheet"]);
    let wall = d["things"].as_array().unwrap().iter().find(|t| t["id"] == wall).unwrap();
    let header = wall["verified"]["sheets"].as_array().unwrap().iter().find(|s| s["opening"] == window["id"]).unwrap_or_else(|| panic!("{wall}"));
    assert_eq!(header["passes"], json!(true), "{header}");
    let (svg, up) = (schedule().await, |s: &Value| s["size"].as_str().unwrap().to_uppercase());
    assert!(svg.contains(&up(&s)) && svg.contains(&up(header)) && !svg.contains("NO CHECK LINKED"), "{} {}: {svg}", up(&s), up(header));
    // The beam carries the roof, not a floor.
    let calc = send(Method::GET, format!("/api/calc/nodes/{}", s["sheet"].as_str().unwrap()), None).await;
    let loads = calc["input"]["loads"].to_string();
    assert!(loads.contains("\"roof\"") && !loads.contains("\"floor\""), "{loads}");
    // Taken out of the window, a find is out of the set.
    let d = send(Method::POST, format!("{base}/things/{}/check", named(&d, "Column PN2")["id"].as_str().unwrap()), Some(json!({ "revision": d["revision"], "right": false }))).await;
    assert!(d["things"].as_array().unwrap().iter().all(|t| t["name"] != "Column PN2"));
}

/// ADR 0183: in a row of beams on posts, each post goes up to its beams and
/// none is left without a place. The copy an earlier version drew the sheets
/// from joins the model (ADR 0192): its calculations give the same loads
/// there, and what was picked on its sheets stays picked. Beams of one mark
/// are one size, on one sheet.
#[tokio::test]
async fn beams_in_a_row_carry_in_the_window_what_they_do_in_the_set() {
    let (h, graph) = harness_on();
    let (token, project, scan) = built_sample(&h, &[3.0, 17.0, 25.0], &[[17.0, 25.0]]).await;
    let send = async |method: Method, path: String, body: Option<Value>| {
        let (status, v) = call(&h, method, &path, Some(&token), body).await;
        assert!(status.is_success(), "{path}: {status} {v}");
        v
    };
    old_copy(&graph, &scan);
    send(Method::POST, format!("{scan}/member-checks"), None).await;
    // The strips of framing on the marked beam, width and place.
    let strips = |r: &Value| -> Vec<(i64, i64, i64)> {
        let tenth = |v: &Value| (v.as_f64().unwrap_or(0.0) * 10.0).round() as i64;
        r["input"]["loads"].as_array().unwrap().iter().map(|l| (tenth(&l["width_ft"]), tenth(&l["from_ft"]), tenth(&l["to_ft"]))).collect()
    };
    let runs = async || send(Method::GET, format!("/api/analysis/projects/{project}/runs"), None).await.as_array().unwrap().clone();
    let of = |all: &[Value], t: &str| all.iter().find(|r| r["title"] == t).unwrap_or_else(|| panic!("no {t}")).clone();
    let was = runs().await;
    // A person hides a post on the roof sheet.
    let on_roof = async || {
        let sheets = send(Method::GET, format!("{scan}/sheets?more=true"), None).await;
        let roof = sheets.as_array().unwrap().iter().find(|s| s["key"] == "roof").unwrap().clone();
        roof["pieces"].as_array().unwrap().iter().find(|p| p["name"].as_str().unwrap().ends_with("PN1")).unwrap_or_else(|| panic!("{}", roof["pieces"])).clone()
    };
    let post = on_roof().await;
    send(Method::POST, format!("{scan}/sheets/pick"), Some(json!({ "sheet": "roof", "piece": post["id"], "show": false }))).await;
    let base = format!("/api/draft/projects/{project}/drawn");
    let mut d = send(Method::GET, base.clone(), None).await;
    d = send(Method::POST, format!("{base}/propose"), Some(json!({ "revision": d["revision"], "scan": scan.rsplit('/').next().unwrap() }))).await;
    // The older copy is gone; its sheets and what was picked came along.
    assert!(d["notes"].to_string().contains("came along"), "{}", d["notes"]);
    let moved = on_roof().await;
    assert_eq!(moved["on"], "hidden");
    assert_ne!(moved["id"], post["id"]);
    let scene = send(Method::GET, format!("{base}/scene"), None).await;
    assert_eq!(scene["notes"], json!([]));
    let set = runs().await;
    assert!(set.len() > 1 && set.iter().all(|r| r["stale"] == json!(false)), "{set:?}");

    let beams: Vec<Value> = d["things"].as_array().unwrap().iter().filter(|t| t["kind"] == "system/beam").cloned().collect();
    assert_eq!(beams.len(), 2);
    for b in &beams {
        d = send(Method::POST, format!("{base}/things/{}/verify", b["id"].as_str().unwrap()), Some(json!({ "revision": d["revision"], "on": true }))).await;
        let t = d["things"].as_array().unwrap().iter().find(|t| t["id"] == b["id"]).unwrap();
        assert_eq!(t["verified"]["sheets"][0]["passes"], json!(true), "{t} {}", d["notes"]);
    }
    let sheet = |b: &Value| d["things"].as_array().unwrap().iter().find(|t| t["id"] == b["id"]).unwrap()["verified"]["sheets"].clone();
    assert_eq!(sheet(&beams[0]), sheet(&beams[1]), "{}", d["notes"]);
    assert_eq!(sheet(&beams[0]).as_array().unwrap().len(), 1);
    let sheets = send(Method::GET, format!("{scan}/sheets"), None).await.to_string();
    assert!(!sheets.contains("SHEETS DIFFER"));
    let all = runs().await;
    assert_eq!(all.len(), was.len(), "each of them has its sheet already");
    assert!(!strips(&of(&was, "Beam B2-2")).is_empty());
    assert_eq!(strips(&of(&all, "Beam B2-2")), strips(&of(&was, "Beam B2-2")));
}

/// ADR 0158: a beam mark on the generated structural sheets is sized by the
/// analysis sheet that checks it, over the span the drawing gives.
#[tokio::test]
async fn a_beam_marks_size_on_the_sheets_comes_from_its_check() {
    let h = harness();
    let admin = login(&h, "admin@ses.test", "admin password 1").await;
    let token = admin["tokens"]["access"].as_str().unwrap().to_string();
    let send = async |method: Method, path: String, body: Option<Value>| {
        let (status, v) = call(&h, method, &path, Some(&token), body).await;
        assert!(status.is_success(), "{path}: {status} {v}");
        v
    };
    let client = send(Method::POST, "/api/project/clients".into(), Some(json!({ "name": "Homes", "code": "HM" }))).await;
    let project = send(Method::POST, "/api/project/projects".into(), Some(json!({ "code": "2027-101", "name": "House", "description": "", "client": client["id"] }))).await;
    let project = project["id"].as_str().unwrap();
    let req = Request::builder()
        .method(Method::POST)
        .uri(format!("/api/draft/projects/{project}/scans?name=Set"))
        .header("authorization", format!("Bearer {token}"))
        .body(Body::from(ses_plan_read::sample::framed_set_pdf()))
        .unwrap();
    let response = h.router.clone().oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let scan: Value = serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    let scan = format!("/api/draft/scans/{}", scan["summary"]["id"].as_str().unwrap());

    // The sample's beam ends on nothing: posts under both ends. Check
    // everything and draw it.
    let set = send(Method::GET, scan.clone(), None).await;
    let plan = set["views"].as_array().unwrap().iter().find(|v| v["title"] == "MAIN FLOOR PLAN").unwrap()["id"].clone();
    for x in [3.0, 17.0] {
        let shape = json!({ "shape": "rect", "x0": x - 0.23, "y0": 9.77, "x1": x + 0.23, "y1": 10.23 });
        send(Method::POST, format!("{scan}/finds"), Some(json!({ "view": plan, "kind": "member/column/post", "shape": shape }))).await;
    }
    let mut r = send(Method::GET, format!("{scan}/review"), None).await;
    for f in r["review"]["finds"].as_array_mut().unwrap() {
        f["status"] = json!("confirmed");
    }
    send(Method::PUT, format!("{scan}/review?version={}", r["revision"]), Some(r["review"].clone())).await;
    draw_set(&h, &token, project, &scan).await;
    let schedule = async || {
        let sheets = send(Method::GET, format!("{scan}/sheets"), None).await;
        sheets.as_array().unwrap().iter().find(|s| s["title"] == "SCHEDULES & NOTES").unwrap()["svg"].as_str().unwrap().to_string()
    };
    assert!(schedule().await.contains("NO CHECK LINKED"));

    // A person hides the header on the roof sheet, and it is off it (ADR 0171).
    let roof = async || {
        let sheets = send(Method::GET, format!("{scan}/sheets?more=true"), None).await;
        sheets.as_array().unwrap().iter().find(|s| s["key"] == "roof").unwrap()["pieces"].as_array().unwrap().iter().find(|p| p["name"].as_str().unwrap().starts_with("Header B2-1")).unwrap().clone()
    };
    let header = roof().await;
    assert_eq!(header["on"], "rule");
    send(Method::POST, format!("{scan}/sheets/pick"), Some(json!({ "sheet": "roof", "piece": header["id"], "show": false }))).await;
    assert_eq!(roof().await["on"], "hidden");

    // One sheet a mark, its span and loads read from the drawing: the
    // window's 3 ft, the beam's 14 ft. The criteria say no weights yet, so
    // it sizes nothing.
    let said = send(Method::POST, format!("{scan}/member-checks"), None).await;
    assert!(said[0].as_str().unwrap().contains("B2-1, B2-2"), "{said}");
    let runs = send(Method::GET, format!("/api/calc/projects/{project}/nodes"), None).await;
    let of = |t: &str| runs.as_array().unwrap().iter().find(|c| c["title"] == t).unwrap()["id"].as_str().unwrap().to_string();
    let get = async |t: &str| send(Method::GET, format!("/api/calc/nodes/{}", of(t)), None).await;
    let span = |c: &Value| c["input"]["supports"][1]["x_ft"].as_f64().unwrap();
    assert!((span(&get("Beam B2-1").await) - 3.0).abs() < 0.02);
    let beam = get("Beam B2-2").await;
    assert!((span(&beam) - 14.0).abs() < 0.02, "{beam}");
    let svg = schedule().await;
    assert!(svg.contains("ITS SHEET HAS NO") && !svg.contains("NO CHECK LINKED"), "{svg}");

    // The criteria say what a square foot weighs. Asked again, nothing is
    // started twice: the same sheets size their marks.
    let criteria = format!("/api/analysis/projects/{project}/criteria");
    let set = async |dead: f64| {
        let dto = send(Method::GET, criteria.clone(), None).await;
        let mut c = dto["criteria"].clone();
        let surface = |id: &str, kind: &str, occupancy: &str| json!({ "id": id, "name": id, "kind": kind, "dead_psf": dead, "occupancy": occupancy, "live_override_psf": null, "serves": null });
        c["surfaces"] = json!([surface("roof", "roof", "ordinary_roof"), surface("floor", "floor", "dwelling_other"), surface("wall", "wall", "no_live")]);
        send(Method::PUT, criteria.clone(), Some(json!({ "expected_revision": c["revision"].as_u64().unwrap_or(0), "criteria": c }))).await;
        send(Method::POST, format!("{scan}/member-checks"), None).await
    };
    set(15.0).await;
    let light = get("Beam B2-2").await;
    let size = |c: &Value| c["result"]["section"]["label"].as_str().unwrap().to_uppercase();
    let svg = schedule().await.replace("&quot;", "\"");
    assert!(svg.contains(&size(&light)) && svg.contains(">OK 0."), "{}: {svg}", size(&light));
    // A heavier floor: a bigger beam, on the sheets as well.
    set(90.0).await;
    let heavy = get("Beam B2-2").await;
    assert_ne!(size(&light), size(&heavy));
    assert!(schedule().await.replace("&quot;", "\"").contains(&size(&heavy)));

    // Change the beam's size on the roof sheet: its analysis sheet takes it
    // and keeps it when the loads move (ADR 0175).
    let sheets = send(Method::GET, format!("{scan}/sheets"), None).await;
    let beam = sheets.as_array().unwrap().iter().flat_map(|s| s["pieces"].as_array().unwrap()).find(|p| p["name"].as_str().unwrap().starts_with("Beam B2-2")).unwrap()["id"].as_str().unwrap().to_string();
    let offered = send(Method::GET, format!("{scan}/sheets/size?piece={beam}"), None).await;
    assert_eq!((&offered["follows"], offered["now"].as_str().unwrap().to_uppercase()), (&json!(true), size(&heavy)));
    let other = offered["sizes"].as_array().unwrap().iter().rfind(|s| s["works"] == true && s["size"] != offered["now"]).unwrap()["size"].as_str().unwrap().to_string();
    let resize = async |to: Value| send(Method::POST, format!("{scan}/sheets/size"), Some(json!({ "piece": beam, "size": to }))).await;
    resize(json!(other)).await;
    let kept = get("Beam B2-2").await;
    assert_eq!((size(&kept), &kept["input"]["kept"]), (other.to_uppercase(), &json!(true)));
    set(15.0).await;
    assert_eq!(size(&get("Beam B2-2").await), other.to_uppercase());
    assert!(schedule().await.replace("&quot;", "\"").contains(&other.to_uppercase()));
    // Back to the lightest that works.
    resize(Value::Null).await;
    assert_eq!(size(&get("Beam B2-2").await), size(&light));
    let (status, _) = call(&h, Method::POST, &format!("{scan}/sheets/size"), Some(&token), Some(json!({ "piece": beam, "size": "a twig" }))).await;
    assert!(status.is_client_error());
    let again = send(Method::GET, format!("/api/calc/projects/{project}/nodes"), None).await;
    assert_eq!(again.as_array().unwrap().len(), runs.as_array().unwrap().len());

    // The sheets run again by themselves after a criteria save. A beam that
    // follows its table takes a new size there too; one an engineer kept
    // does not (ADR 0174).
    let weigh = async |dead: f64| {
        let dto = send(Method::GET, criteria.clone(), None).await;
        let mut c = dto["criteria"].clone();
        for s in c["surfaces"].as_array_mut().unwrap() {
            s["dead_psf"] = json!(dead);
        }
        send(Method::PUT, criteria.clone(), Some(json!({ "expected_revision": c["revision"], "criteria": c }))).await;
        for _ in 0..200 {
            let c = get("Beam B2-2").await;
            if c["stale"] == false && c["input"]["loads"][0]["cases"][0]["value"] == json!(dead) {
                return c;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        panic!("the beam was not run again");
    };
    let back = weigh(15.0).await;
    assert_eq!((size(&back), &back["passes"]), (size(&light), &json!(true)));
    let mut input = back["input"].clone();
    input["kept"] = json!(true);
    send(Method::PUT, format!("/api/calc/nodes/{}", of("Beam B2-2")), Some(json!({ "title": "Beam B2-2", "input": input }))).await;
    let kept = weigh(90.0).await;
    assert_eq!((size(&kept), &kept["passes"]), (size(&light), &json!(false)), "the engineer's section stays, and says it fails");
}

/// A large file goes in over a real connection in pieces, one of which is
/// stored though its answer is lost, and comes back in parts (ADR 0198).
#[tokio::test]
async fn a_file_is_sent_in_pieces_and_read_in_parts() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use suite_library::client;
    use suite_library::dto::UploadMeta;

    let h = harness();
    let admin = login(&h, "admin@ses.test", "admin password 1").await;
    let token = admin["tokens"]["access"].as_str().unwrap().to_string();
    let pieces = Arc::new(AtomicUsize::new(0));
    let seen = pieces.clone();
    let router = h.router.clone().layer(axum::middleware::from_fn(
        move |request: axum::extract::Request, next: axum::middleware::Next| {
            let seen = seen.clone();
            async move {
                let piece = request.method() == Method::PATCH;
                let answer = next.run(request).await;
                if piece && seen.fetch_add(1, Ordering::SeqCst) == 1 {
                    return axum::response::IntoResponse::into_response(StatusCode::BAD_GATEWAY);
                }
                answer
            }
        },
    ));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

    let api = ses_ports::client::ApiClient::new(base);
    api.login("admin@ses.test", "admin password 1").await.unwrap();
    let bytes: Vec<u8> = (0..10_000_000u32).map(|i| (i / 5) as u8).collect();
    let mut heard = Vec::new();
    let transfer = client::send_file(
        &api,
        bytes.len() as u64,
        async |at, len| Ok(bytes[at as usize..at as usize + len].to_vec()),
        async |_| {},
        |held| heard.push(held),
    )
    .await
    .unwrap();
    assert_eq!(pieces.load(Ordering::SeqCst), 3, "the piece that was stored is not sent again");
    assert_eq!(heard.last(), Some(&(bytes.len() as u64)));
    let meta = UploadMeta { filename: "tower & crane.dwg".into(), ..Default::default() };
    let doc = client::upload_shared(&api, &meta, &client::Sent::File(transfer)).await.unwrap();
    assert_eq!(doc.edition.byte_len, bytes.len() as u64);

    // A drawing and its reference, as one item.
    let mut files = Vec::new();
    for (path, bytes) in [("Plans/S-1.dwg", &b"AC1032 main"[..]), ("Refs/grid.dwg", b"AC1032 grid")] {
        let transfer = client::send_file(&api, bytes.len() as u64, async |at, len| Ok(bytes[at as usize..at as usize + len].to_vec()), async |_| {}, |_| {}).await.unwrap();
        files.push(suite_library::dto::SentFile { path: path.into(), transfer });
    }
    let meta = UploadMeta { filename: "S-1.dwg".into(), ..Default::default() };
    let set = client::upload_shared(&api, &meta, &client::Sent::Set(files)).await.unwrap().edition;
    assert_eq!((set.media.as_str(), set.set.len()), ("image/vnd.dwg", 2));
    assert_eq!(client::open_edition(&api, set.id, 0).await.unwrap(), b"AC1032 main");
    assert_eq!(client::open_edition(&api, set.id, 1).await.unwrap(), b"AC1032 grid");
    assert!(client::open_edition(&api, set.id, 2).await.is_err());
    assert_eq!(client::open_doc(&api, doc.id).await.unwrap(), bytes);

    let get = |name: &'static str, value: String| {
        let request = Request::builder()
            .uri(client::doc_file(doc.id))
            .header("authorization", format!("Bearer {token}"))
            .header(name, value)
            .body(Body::empty())
            .unwrap();
        h.router.clone().oneshot(request)
    };
    let part = get("range", "bytes=5000000-6999999".into()).await.unwrap();
    assert_eq!(part.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(part.headers()["content-range"], "bytes 5000000-6999999/10000000");
    assert_eq!(part.headers()["content-length"], "2000000");
    assert_eq!(part.headers()["x-content-type-options"], "nosniff");
    let tag = part.headers()["etag"].to_str().unwrap().to_string();
    assert_eq!(part.into_body().collect().await.unwrap().to_bytes(), &bytes[5_000_000..7_000_000]);
    assert_eq!(get("if-none-match", tag).await.unwrap().status(), StatusCode::NOT_MODIFIED);
    let past = get("range", "bytes=10000000-".into()).await.unwrap();
    assert_eq!(past.status(), StatusCode::RANGE_NOT_SATISFIABLE);
    let (status, _) = call(&h, Method::POST, "/api/library/transfers", None, Some(json!({"size": 5}))).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_built_sheet_runs_as_a_calculator_through_the_api() {
    let h = harness();
    let token = login(&h, "admin@ses.test", "admin password 1").await["tokens"]["access"].as_str().unwrap().to_string();
    let t = Some(token.as_str());
    let program = json!({
        "name": "Tie",
        "groups": [{ "id": "a", "title": "Tie" }],
        "inputs": [
            { "id": "P", "label": "Pull", "unit": "kip", "group": "a", "start": 12.0 },
            { "id": "A", "label": "Area", "unit": "in²", "group": "a", "start": 3.0 },
        ],
        "steps": [
            { "id": "ft", "label": "Stress", "unit": "psi", "group": "a", "formula": { "kind": "units", "text": "P/A" } },
            { "id": "r", "label": "Tension", "group": "a", "role": "check", "formula": { "kind": "units", "text": "ft/(5 ksi)" } },
        ],
    });
    assert_eq!(call(&h, Method::POST, "/api/programs", None, Some(program.clone())).await.0, StatusCode::UNAUTHORIZED);
    let (status, tried) = call(&h, Method::POST, "/api/programs/try", t, Some(json!({ "program": program }))).await;
    assert_eq!((status, &tried["problems"][0]["at"]), (StatusCode::OK, &json!("ft")), "{tried}");
    assert!(tried["problems"][0]["text"].as_str().unwrap().contains("is a unit"), "{tried}");

    let program: Value = serde_json::from_str(&program.to_string().replace("\"ft\"", "\"f\"").replace("ft/(", "f/(")).unwrap();
    let (status, made) = call(&h, Method::POST, "/api/programs", t, Some(program)).await;
    assert_eq!((status, &made["problems"]), (StatusCode::CREATED, &json!([])), "{made}");
    let at = format!("/api/programs/{}/versions", made["id"].as_str().unwrap());
    let (status, kept) = call(&h, Method::POST, &format!("{at}?version={}", made["revision"]), t, Some(json!({ "note": "" }))).await;
    assert_eq!((status, &kept["kept"]), (StatusCode::OK, &json!(1)), "{kept}");
    let method = kept["method"].as_str().unwrap();
    let (status, schema) = call(&h, Method::GET, &format!("/api/calc/methods/{method}/schema"), t, None).await;
    assert_eq!((status, &schema["inputs"][0]["label"]), (StatusCode::OK, &json!("Pull")), "{schema}");
    assert_eq!(call(&h, Method::GET, &at, t, None).await.1[0]["number"], json!(1));
}
