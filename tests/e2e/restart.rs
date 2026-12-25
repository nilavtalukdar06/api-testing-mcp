use std::fs;
use std::thread;
use std::time::Duration;

use fernet::Fernet;
use serde_json::json;

use crate::mock::{Mock, Response};
use crate::support::{Client, DataDir, case, get};

#[test]
fn abandoned_runs_and_changed_keys() {
    let mock = Mock::start(|_| {
        thread::sleep(Duration::from_millis(300));
        Response::json(200, json!({}))
    });
    let root = DataDir::new();
    let first = Client::start(&root);
    let api = first.register("a", &mock.url);
    let auth =
        json!({"api_id": api, "auth_type": "bearer", "credentials": {"token": "tok-123456"}});
    first.ok("configure_auth", auth.clone());
    let cases: Vec<_> = (0..30)
        .map(|i| case(&api, &format!("c{i}"), &[get("/", &[])]))
        .collect();
    let suite = first.ok("save_test_suite", json!({"name": "s", "test_cases": cases}));
    let suite = json!({"suite_id": suite["suite_id"]});
    let run = first.ok(
        "run_test_suite",
        json!({"suite_id": suite["suite_id"], "wait_seconds": 0.5}),
    );
    assert_eq!(run["status"], "running");
    let run = json!({"execution_id": run["execution_id"]});

    let second = Client::start(&root);
    assert_eq!(
        second.ok("get_test_results", run.clone())["status"],
        "running"
    );
    drop(second);
    drop(first);
    let later = Client::start(&root);
    let seen = later.ok("get_test_results", run);
    assert_eq!(seen["status"], "cancelled");
    assert!(seen["not_run"].as_i64() > Some(0));
    later.ok("delete_test_suite", suite);
    drop(later);

    let request = json!({"method": "GET", "url": "/", "api_id": api});
    let key = root.join(".secret.key");
    for (value, message) in [
        (Fernet::generate_key(), "different encryption key"),
        ("junk".to_string(), "key is not valid"),
    ] {
        fs::write(&key, value).unwrap();
        Client::start(&root).fails("execute_request", request.clone(), message);
    }
    fs::write(&key, Fernet::generate_key()).unwrap();
    let c = Client::start(&root);
    c.ok("configure_auth", auth);
    assert_eq!(c.ok("execute_request", request)["status_code"], 200);
}
