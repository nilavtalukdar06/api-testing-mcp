use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::mock::{Mock, Response};
use crate::support::{
    Client, DataDir, NOWHERE, case, check, count, each, get, list, named, random_id, rows, status,
    text, with,
};

const TOKEN: &str = "tok-123456789";

fn spec() -> Value {
    let schema = |name: &str| json!({"$ref": format!("#/components/schemas/{name}")});
    let body = |name: &str| json!({"required": true, "content": {"application/json": {"schema": schema(name)}}});
    let answer = |schema: Value| json!({"description": "ok", "content": {"application/json": {"schema": schema}}});
    json!({
        "openapi": "3.0.3",
        "info": {"title": "Shop", "version": "1"},
        "security": [{"bearer": []}],
        "components": {
            "securitySchemes": {"bearer": {"type": "http", "scheme": "bearer"}},
            "schemas": {
                "Creds": {"type": "object", "required": ["email", "password"], "properties": {
                    "email": {"type": "string"}, "password": {"type": "string"}}},
                "User": {"type": "object", "required": ["id"], "properties": {"id": {"type": "integer"}}},
                "NewOrder": {"type": "object", "required": ["userId", "qty"], "properties": {
                    "userId": {"type": "integer"}, "qty": {"type": "integer", "minimum": 1, "maximum": 5}}},
                "Order": {"type": "object", "required": ["id"], "properties": {"id": {"type": "integer"}}}
            }
        },
        "paths": {
            "/users": {"post": {"security": [], "requestBody": body("Creds"), "responses": {"201": answer(schema("User"))}}},
            "/auth/login": {"post": {"security": [], "requestBody": body("Creds"), "responses": {"200": answer(
                json!({"type": "object", "properties": {"access_token": {"type": "string"}}}))}}},
            "/orders": {"post": {"requestBody": body("NewOrder"), "responses": {"201": answer(schema("Order"))}}},
            "/orders/{id}": {
                "parameters": [{"name": "id", "in": "path", "required": true, "schema": {"type": "integer"}}],
                "get": {"responses": {"200": answer(schema("Order"))}}
            }
        }
    })
}

fn shop(bug: Arc<AtomicBool>) -> Mock {
    let bearer = format!("Bearer {TOKEN}");
    Mock::start(move |request| match &*request.path {
        "/openapi.json" => Response::json(200, spec()),
        "/slow" => {
            thread::sleep(Duration::from_millis(700));
            Response::json(200, json!({}))
        }
        "/users" => Response::json(201, json!({"id": 7})),
        "/auth/login" => Response::json(200, json!({"access_token": TOKEN}))
            .header("Set-Cookie", "sid=cookie-abc123456"),
        _ if request.header("authorization") != Some(&bearer) => Response::json(401, json!({})),
        "/orders" => {
            let order = request.json();
            if order.get("qty").is_none() || order.get("userId").is_none() {
                return Response::json(400, json!({}));
            }
            match (order["userId"].as_i64(), order["qty"].as_i64()) {
                (Some(_), Some(1..=5)) => Response::json(201, json!({"id": 99})),
                (Some(_), Some(6..)) if bug.load(Ordering::Relaxed) => {
                    Response::json(201, json!({"id": 99}))
                }
                _ => Response::json(422, json!({})),
            }
        }
        "/orders/99" => Response::json(200, json!({"id": 99})),
        _ => Response::json(404, json!({})),
    })
}

#[test]
fn generated_suite() {
    let bug = Arc::new(AtomicBool::new(true));
    let (root, mock) = (DataDir::new(), shop(bug.clone()));
    let c = Client::start(&root);
    let api = c.register("shop", &mock.url);
    c.ok("discover_api", json!({"api_id": api}));
    let ids = c.endpoints(&api);
    let made = c.ok(
        "generate_workflow_tests",
        json!({"api_id": api, "workflow_description": "sign up, then log in, then create an order, then get the order"}),
    );
    let flow = &made["test_cases"][0];
    let edges = c.ok(
        "generate_edge_cases",
        json!({"endpoint_id": ids["POST /orders"]}),
    );
    let edges = each(&edges["test_cases"], "draft_id");
    let security = c.ok(
        "generate_security_tests",
        json!({"endpoint_id": ids["GET /orders/{id}"]}),
    );
    let no_credentials = &security["test_cases"][0];
    let mut drafts = vec![flow["draft_id"].clone(), no_credentials["draft_id"].clone()];
    drafts.extend(edges.iter().cloned());
    let suite = c.ok(
        "save_test_suite",
        json!({"name": "all", "test_cases": drafts}),
    );
    let suite_id = &suite["suite_id"];
    let id =
        |draft: &Value| named(&suite["test_cases"], text(&draft["name"]))["test_case_id"].clone();
    let scenario = json!({"scenario_id": id(flow)});

    let run = c.ok("run_test_scenario", scenario.clone());
    assert_eq!(
        (&run["status"], &run["failed"]),
        (&json!("completed"), &json!(1))
    );
    let steps = &run["test_cases"][0]["steps"];
    assert_eq!(
        each(steps, "status"),
        ["failed", "skipped", "skipped", "skipped"]
    );
    assert!(text(&steps[0]["error"]).contains("{{email}}"));

    c.ok(
        "set_request_variables",
        json!({"api_id": api, "variables": {"email": "a@b.test", "password": "password-123"}}),
    );
    let run = c.ok("run_test_scenario", scenario);
    assert_eq!(run["passed"], 1);
    assert_eq!(run["test_cases"][0]["steps"], json!([]));
    let details = c.ok("get_api_details", json!({"api_id": api}));
    assert_eq!(
        each(&details["environments"][0]["variables"], "key"),
        ["email", "password"]
    );

    c.ok(
        "configure_auth",
        json!({"api_id": api, "auth_type": "bearer", "credentials": {"token": TOKEN}}),
    );
    let run = c.ok("run_test_suite", json!({"suite_id": suite_id}));
    assert_eq!(
        (&run["status"], &run["not_run"]),
        (&json!("completed"), &json!(0))
    );
    assert_eq!(run["total"], edges.len() + 2);
    assert_eq!(run["test_cases"][0]["status"], "failed");
    let above =
        |case: &Value| case["status"] == "failed" && text(&case["name"]).contains("above maximum");
    assert!(list(&run["test_cases"]).iter().any(above));
    let this_run = json!({"execution_id": run["execution_id"]});
    assert_eq!(
        c.ok("get_test_results", this_run.clone())["failed"],
        run["failed"]
    );
    bug.store(false, Ordering::Relaxed);
    let rerun = c.ok("rerun_failed_tests", this_run);
    assert_ne!(rerun["execution_id"], run["execution_id"]);
    assert_eq!(rerun["total"], run["failed"]);
    assert!(rerun["passed"].as_i64() >= Some(1));

    c.ok(
        "set_request_variables",
        json!({"api_id": api, "variables": {"id": "99"}, "secret": false}),
    );
    let single = c.ok("run_test_case", json!({"test_case_id": id(no_credentials)}));
    assert_eq!(
        (&single["passed"], &single["total"]),
        (&json!(1), &json!(1))
    );
    c.fails(
        "rerun_failed_tests",
        json!({"execution_id": single["execution_id"]}),
        "",
    );
    c.fails("run_test_suite", json!({"suite_id": random_id()}), "");
    c.fails("run_test_case", json!({"test_case_id": random_id()}), "");
    c.fails(
        "run_test_suite",
        json!({"suite_id": suite_id, "environment_id": random_id()}),
        "",
    );
    c.fails("get_test_results", json!({"execution_id": random_id()}), "");
    c.fails(
        "stop_test_execution",
        json!({"execution_id": random_id()}),
        "",
    );

    let down = c.ok(
        "register_environment",
        json!({"api_id": api, "name": "down", "base_url": NOWHERE}),
    );
    let run = c.ok(
        "run_test_suite",
        json!({"suite_id": suite_id, "environment_id": down["id"]}),
    );
    assert_eq!(run["environment"], "down");
    assert_eq!(run["failed"], run["total"]);
    let error = |sign: &str| {
        let cases = list(&run["test_cases"]);
        cases
            .iter()
            .any(|case| text(&case["steps"][0]["error"]).contains(sign))
    };
    assert!(error("ConnectError") && error("Unknown variable"));

    let db = root.database();
    for table in ["step_results", "assertion_results"] {
        let kept = format!("{:?}", rows(&db, &format!("SELECT * FROM {table}")));
        for secret in [TOKEN, "password-123", "cookie-abc123456"] {
            assert!(!kept.contains(secret), "{secret} is in {table}");
        }
    }
    c.ok("unregister_api", json!({"api_id": api}));
    for table in ["test_executions", "step_results", "assertion_results"] {
        assert_eq!(count(&db, table), 0, "{table}");
    }
}

#[test]
fn assertions_and_timeouts() {
    let (root, mock) = (DataDir::new(), shop(Arc::default()));
    let c = Client::start(&root);
    let api = c.register("shop", &mock.url);
    c.ok(
        "configure_auth",
        json!({"api_id": api, "auth_type": "bearer", "credentials": {"token": TOKEN}}),
    );
    let right = [
        status(200),
        check("status", "in", [200, 201]),
        check("status", "not_in", [500]),
        check("status", "less_than", 300),
        check("headers.Content-Type", "contains", "json"),
        check("body", "type", "object"),
        check("body[\"id\"]", "type", "integer"),
        check("body.id", "equals", 99),
        check("body.nope", "exists", false),
        check("body.nope", "not_equals", "x"),
        check("body", "contains", "id"),
    ];
    let wrong = [
        check("body.id", "equals", "99"),
        check("body.nope", "exists", Value::Null),
        check("body.id", "contains", 9),
        check("junk", "equals", 1),
    ];
    let slow = with(get("/slow", &[]), json!({"timeout_ms": 100}));
    let suite = c.ok(
        "save_test_suite",
        json!({"name": "ops", "test_cases": [
            case(&api, "right", &[get("/orders/99", &right)]),
            case(&api, "wrong", &[get("/orders/99", &wrong)]),
            case(&api, "implicit", &[get("/missing", &[])]),
            case(&api, "timeout", &[slow])]}),
    );
    let run = c.ok("run_test_suite", json!({"suite_id": suite["suite_id"]}));
    let result = |name: &str| named(&run["test_cases"], name);
    assert_eq!(result("right")["status"], "passed", "{run}");
    assert_eq!(
        list(&result("wrong")["steps"][0]["failed_assertions"]).len(),
        4
    );
    assert!(text(&result("implicit")["steps"][0]["error"]).contains("404"));
    assert!(text(&result("timeout")["steps"][0]["error"]).contains("Timeout"));
}

#[test]
fn stopping_a_run() {
    let (root, mock) = (DataDir::new(), shop(Arc::default()));
    let c = Client::start(&root);
    let api = c.register("shop", &mock.url);
    let cases: Vec<_> = (0..10)
        .map(|i| case(&api, &format!("s{i}"), &[get("/slow", &[])]))
        .collect();
    let suite = c.ok(
        "save_test_suite",
        json!({"name": "slow", "test_cases": cases}),
    );
    let start = Instant::now();
    let run = c.ok(
        "run_test_suite",
        json!({"suite_id": suite["suite_id"], "wait_seconds": 0.2}),
    );
    assert!(
        run["status"] == "running" || run["status"] == "pending",
        "{run}"
    );
    assert!(start.elapsed() < Duration::from_secs(2));
    let this_run = json!({"execution_id": run["execution_id"]});
    c.fails("rerun_failed_tests", this_run.clone(), "");
    let stopped = c.ok("stop_test_execution", this_run.clone());
    assert_eq!(stopped["status"], "cancelled");
    assert!(stopped["not_run"].as_i64() >= Some(7));
    thread::sleep(Duration::from_secs(2));
    let later = c.ok("get_test_results", this_run.clone());
    assert_eq!(later["status"], "cancelled");
    assert_eq!(later["passed"], stopped["passed"]);
    assert_eq!(c.ok("stop_test_execution", this_run)["status"], "cancelled");

    let full = c.ok("run_test_suite", json!({"suite_id": suite["suite_id"]}));
    assert_eq!(
        (&full["status"], &full["passed"]),
        (&json!("completed"), &json!(10))
    );
    let done = c.ok(
        "stop_test_execution",
        json!({"execution_id": full["execution_id"]}),
    );
    assert_eq!(done["status"], "completed");
}
