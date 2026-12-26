use std::collections::BTreeSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use crate::mock::{Mock, Response};
use crate::support::{
    Client, DataDir, case, check, count, each, get, list, named, status, step, text, with,
};

const KEY: &str = "k3y-SECRET-777";

fn spec() -> Value {
    let ok = json!({"200": {"description": "ok"}});
    let plain = json!({"responses": ok});
    json!({
        "openapi": "3.0.3",
        "info": {"title": "t", "version": "1"},
        "servers": [{"url": "/v1"}],
        "components": {"securitySchemes": {"k": {"type": "apiKey", "in": "header", "name": "X-API-Key"}}},
        "paths": {
            "/items": {"get": {"security": [{"k": []}], "responses": ok}, "post": plain},
            "/items/{id}": {"get": plain, "delete": plain},
            "/health": {"get": plain},
            "/login": {"post": {"responses": ok, "requestBody": {"content": {
                "application/x-www-form-urlencoded": {"schema": {
                    "type": "object", "required": ["username", "password"],
                    "properties": {"username": {"type": "string", "minLength": 2},
                                   "password": {"type": "string"}, "age": {"type": "integer"}}}}}}}}
        }
    })
}

struct Api {
    mock: Mock,
    items: Arc<Mutex<BTreeSet<i64>>>,
    fail_login: Arc<AtomicBool>,
}

impl Api {
    fn start(elsewhere: String) -> Api {
        let items = Arc::new(Mutex::new(BTreeSet::new()));
        let fail_login = Arc::new(AtomicBool::new(false));
        let (kept, failing) = (items.clone(), fail_login.clone());
        let mock = Mock::start(move |request| {
            let path = &*request.path;
            let allowed = request.header("x-api-key") == Some(KEY);
            match (&*request.method, path) {
                (_, "/private/openapi.json" | "/moved/openapi.json") if !allowed => {
                    Response::json(401, json!({}))
                }
                (_, "/private/openapi.json") => Response::json(200, spec()),
                (_, "/moved/openapi.json") => {
                    Response::json(302, json!({})).header("Location", &format!("{elsewhere}/x"))
                }
                (_, "/login") if failing.load(Ordering::Relaxed) => Response::json(500, json!({})),
                (_, "/login") => Response::json(200, json!({"token": "tok-123456789"})),
                ("POST", _) => {
                    kept.lock().unwrap().insert(7);
                    Response::json(200, json!({"id": 7}))
                }
                ("DELETE", _) => {
                    let id = path.rsplit('/').next().unwrap().parse().unwrap();
                    kept.lock().unwrap().remove(&id);
                    Response::json(200, json!({"path": path}))
                }
                _ => {
                    if path == "/slow" {
                        thread::sleep(Duration::from_millis(400));
                    }
                    Response::json(200, json!({"path": path}))
                }
            }
        });
        Api {
            mock,
            items,
            fail_login,
        }
    }

    fn items(&self) -> Vec<i64> {
        self.items.lock().unwrap().iter().copied().collect()
    }

    fn log(&self) -> Vec<(String, String, Option<String>)> {
        let describe = |r: crate::mock::Request| {
            let key = r.header("x-api-key").map(str::to_string);
            (r.method, r.path, key)
        };
        self.mock.log().into_iter().map(describe).collect()
    }
}

struct Shop {
    c: Client,
    api: Value,
    mock: Api,
    other: Api,
    root: DataDir,
}

impl Shop {
    fn new() -> Shop {
        let other = Api::start(String::new());
        let mock = Api::start(other.mock.url.clone());
        let root = DataDir::new();
        let c = Client::start(&root);
        let api = c.register("shop", &mock.mock.url);
        Shop {
            c,
            api,
            mock,
            other,
            root,
        }
    }

    #[track_caller]
    fn save(&self, cases: &[Value]) -> Value {
        self.c
            .ok("save_test_suite", json!({"name": "s", "test_cases": cases}))
    }

    #[track_caller]
    fn set_key(&self) {
        self.c.ok(
            "configure_auth",
            json!({"api_id": self.api, "auth_type": "api_key", "credentials": {"key": KEY}}),
        );
    }

    #[track_caller]
    fn send(&self) {
        let request = json!({"method": "GET", "url": "/x", "api_id": self.api});
        self.c.ok("execute_request", request);
    }

    fn private_spec(&self) -> Value {
        let url = format!("{}/private/openapi.json", self.mock.mock.url);
        json!({"api_id": self.api, "spec_url": url})
    }
}

#[test]
fn setup_and_cleanup() {
    let shop = Shop::new();
    let (c, api, mock) = (&shop.c, &shop.api, &shop.mock);
    let ok = [status(200)];
    let login = with(
        get("/login", &ok),
        json!({"extract": {"token": "body.token"}}),
    );
    let login = with(case(api, "login", &[login]), json!({"phase": "setup"}));
    let create = with(
        step("POST", "/items", &ok),
        json!({"extract": {"item": "body.id"}}),
    );
    let create = case(
        api,
        "create",
        &[
            create,
            get("/x/{{token}}", &ok),
            get("/x", &[check("status", "equals", 999)]),
        ],
    );
    let isolated = case(api, "isolated", &[get("/x/{{item}}", &ok)]);
    let remove = case(api, "remove", &[step("DELETE", "/items/{{item}}", &ok)]);
    let remove = with(remove, json!({"phase": "cleanup"}));
    let suite = shop.save(&[remove, create, isolated, login]);
    let suite_id = json!({"suite_id": suite["suite_id"]});
    let create_id = json!({"test_case_id": named(&suite["test_cases"], "create")["test_case_id"]});

    let run = c.ok("run_test_suite", suite_id.clone());
    assert_eq!([&run["total"], &run["passed"], &run["failed"]], [2, 0, 2]);
    let log = mock.log();
    assert_eq!(log[0].1, "/login");
    let last = log.last().unwrap();
    assert_eq!((&*last.0, &*last.1), ("DELETE", "/items/7"));
    assert!(
        mock.items().is_empty(),
        "not cleaned up after a failed test"
    );
    let isolated = named(&run["test_cases"], "isolated");
    assert!(text(&isolated["steps"][0]["error"]).contains("{{item}}"));

    let run_id = json!({"execution_id": run["execution_id"]});
    let summary = c.ok("get_test_summary", run_id.clone());
    assert_eq!(summary["by_test_type"]["happy_path"]["total"], 2);
    assert_eq!(c.ok("rerun_failed_tests", run_id.clone())["total"], 2);
    assert!(mock.items().is_empty());
    assert_eq!(c.ok("run_test_case", create_id.clone())["total"], 1);
    assert!(mock.items().is_empty());
    c.fails(
        "create_baseline",
        with(suite_id.clone(), run_id),
        "nothing to keep",
    );

    let exported = c.ok("export_postman_collection", suite_id.clone());
    let collection: Value = serde_json::from_str(text(&exported["content"])).unwrap();
    assert_eq!(
        each(&collection["item"], "name"),
        ["login", "create", "isolated", "remove"]
    );
    assert_eq!(
        c.ok("get_test_case", create_id)["requires_variables"],
        json!([])
    );

    mock.fail_login.store(true, Ordering::Relaxed);
    let run = c.ok("run_test_suite", suite_id);
    assert_eq!(
        (&run["status"], &run["not_run"]),
        (&json!("failed"), &json!(2))
    );
    assert_eq!(run["test_cases"][0]["phase"], "setup");
    c.fails(
        "rerun_failed_tests",
        json!({"execution_id": run["execution_id"]}),
        "Setup failed",
    );
}

#[test]
fn cleanup_runs_after_a_stop() {
    let shop = Shop::new();
    let (c, api, mock) = (&shop.c, &shop.api, &shop.mock);
    let make = with(
        step("POST", "/items", &[]),
        json!({"extract": {"item": "body.id"}}),
    );
    let mut cases = vec![case(api, "make", &[make])];
    cases.extend((0..10).map(|i| case(api, &format!("slow {i}"), &[get("/slow", &[])])));
    let remove = case(api, "remove", &[step("DELETE", "/items/{{item}}", &[])]);
    cases.push(with(remove, json!({"phase": "cleanup"})));
    let suite = shop.save(&cases);
    let run = c.ok(
        "run_test_suite",
        json!({"suite_id": suite["suite_id"], "wait_seconds": 0.6}),
    );
    assert_eq!(run["status"], "running");
    assert_eq!(mock.items(), [7]);
    c.fails(
        "delete_test_suite",
        json!({"suite_id": suite["suite_id"]}),
        "still running",
    );
    let first = &suite["test_cases"][0]["test_case_id"];
    c.fails(
        "update_test_case",
        json!({"test_case_id": first, "steps": [get("/a", &[])]}),
        "still running",
    );
    let stopped = c.ok(
        "stop_test_execution",
        json!({"execution_id": run["execution_id"]}),
    );
    assert_eq!(stopped["status"], "cancelled");
    assert!(stopped["not_run"].as_i64() > Some(5));
    assert!(mock.items().is_empty());
}

#[test]
fn editing_and_deleting_a_suite() {
    let shop = Shop::new();
    let (c, api) = (&shop.c, &shop.api);
    let ok = [status(200)];
    let wrong = [status(200), check("body.path", "equals", "/wrong")];
    let suite = shop.save(&[
        case(api, "a", &[get("/a", &wrong), get("/b", &ok)]),
        case(api, "b", &[get("/b", &ok)]),
    ]);
    let suite_id = &suite["suite_id"];
    let (a, b) = (
        &suite["test_cases"][0]["test_case_id"],
        &suite["test_cases"][1]["test_case_id"],
    );
    let run = || c.ok("run_test_suite", json!({"suite_id": suite_id}));
    let read_a = || c.ok("get_test_case", json!({"test_case_id": a}));
    let set_steps = |steps: &Value| {
        c.ok(
            "update_test_case",
            json!({"test_case_id": a, "steps": steps}),
        )
    };
    assert_eq!(run()["failed"], 1);

    let mut steps = read_a()["steps"].take();
    steps[0]["assertions"][1]["expected"] = json!("/a");
    let fixed = c.ok(
        "update_test_case",
        json!({"test_case_id": a, "name": "A", "steps": steps}),
    );
    assert_eq!((&fixed["name"], &fixed["steps"]), (&json!("A"), &steps));
    let second = run();
    assert_eq!(second["passed"], 2);
    let base = c.ok(
        "create_baseline",
        json!({"suite_id": suite_id, "execution_id": second["execution_id"]}),
    );

    steps.as_array_mut().unwrap().push(get("/c", &ok));
    set_steps(&steps);
    let old = c.ok(
        "get_test_results",
        json!({"execution_id": second["execution_id"]}),
    );
    assert_eq!(each(&old["test_cases"], "status"), ["passed", "passed"]);
    let report = c.ok(
        "detect_regressions",
        json!({"current_execution_id": run()["execution_id"], "baseline_id": base["baseline_id"]}),
    );
    assert_eq!(
        (&report["regressed"], &report["compared_cases"]),
        (&json!(false), &json!(2))
    );
    set_steps(&json!([get("/a", &ok)]));
    assert_eq!(list(&read_a()["steps"]).len(), 1);

    let disable = json!({"test_case_id": b, "is_enabled": false, "priority": "low"});
    c.ok("update_test_case", disable);
    assert_eq!(run()["total"], 1);
    c.fails(
        "update_test_case",
        json!({"test_case_id": b}),
        "Nothing to change",
    );

    let more = c.ok(
        "add_test_cases",
        json!({"suite_id": suite_id, "test_cases": [read_a()]}),
    );
    assert_eq!(each(&more["test_cases"], "name"), ["A", "b", "A"]);
    let second_api = c.register("other", &shop.mock.mock.url);
    let foreign = case(&second_api, "x", &[get("/", &[])]);
    c.fails(
        "add_test_cases",
        json!({"suite_id": suite_id, "test_cases": [foreign]}),
        "same API",
    );

    c.ok(
        "delete_baseline",
        json!({"baseline_id": base["baseline_id"]}),
    );
    let listed = c.ok("list_test_suites", json!({"api_id": api}));
    assert_eq!(listed[0]["baselines"], json!([]));
    let gone = c.ok("delete_test_suite", json!({"suite_id": suite_id}));
    assert_eq!(
        gone["also_deleted"],
        json!({"test_cases": 3, "test_executions": 4, "baselines": 0})
    );
    assert_eq!(count(&shop.root.database(), "step_results"), 0);
    shop.save(&[case(api, "a", &[get("/a", &[])])]);
}

#[test]
fn environment_changes_and_secrets() {
    let shop = Shop::new();
    let (c, api) = (&shop.c, &shop.api);
    let (url, other_url) = (&shop.mock.mock.url, &shop.other.mock.url);
    let sent = |method: &str, path: &str, key: Option<&str>| {
        Some((
            method.to_string(),
            path.to_string(),
            key.map(str::to_string),
        ))
    };
    let dev = c.ok(
        "register_environment",
        json!({"api_id": api, "name": "dev", "base_url": url, "variables": {"password": "hunter2-long"}}),
    );
    c.ok(
        "set_request_variables",
        json!({"api_id": api, "variables": {"page": "1"}, "secret": false}),
    );
    shop.set_key();
    let target = json!({"api_id": api, "environment_id": dev["id"]});
    let update = |fields: Value| c.ok("update_environment", with(target.clone(), fields));

    let same = update(json!({"name": "local", "base_url": format!("{url}/v1")}));
    assert_eq!(
        (&same["name"], &same["secrets_removed"]),
        (&json!("local"), &json!(false))
    );
    assert_eq!(list(&same["variables"]).len(), 2);
    let move_away = with(target.clone(), json!({"base_url": other_url}));
    c.fails("update_environment", move_away, "keep_secrets");
    shop.send();
    assert_eq!(shop.mock.log().pop(), sent("GET", "/v1/x", Some(KEY)));
    assert!(shop.other.log().is_empty());

    let moved = update(json!({"base_url": other_url, "keep_secrets": false}));
    assert_eq!(moved["secrets_removed"], true);
    assert_eq!(each(&moved["variables"], "key"), ["page"]);
    shop.send();
    assert_eq!(shop.other.log().len(), 1);
    assert_eq!(shop.other.log().pop(), sent("GET", "/x", None));
    shop.set_key();
    let kept = update(json!({"base_url": url, "keep_secrets": true}));
    assert_eq!(kept["secrets_removed"], false);
    shop.send();
    assert_eq!(shop.mock.log().pop(), sent("GET", "/x", Some(KEY)));

    let page = json!({"api_id": api, "name": "page"});
    assert_eq!(
        c.ok("delete_request_variable", page.clone())["variables"],
        json!([])
    );
    c.fails("delete_request_variable", page, "no variable");

    let two = c.ok(
        "register_environment",
        json!({"api_id": api, "name": "two", "base_url": url}),
    );
    let two = json!({"api_id": api, "environment_id": two["id"]});
    c.fails(
        "update_environment",
        with(two.clone(), json!({"name": "local"})),
        "already has",
    );
    let suite = shop.save(&[case(api, "a", &[get("/a", &[])])]);
    c.ok("run_test_suite", json!({"suite_id": suite["suite_id"]}));
    c.fails("delete_environment", target.clone(), "active environment");
    c.ok("switch_environment", two.clone());
    let gone = c.ok("delete_environment", target.clone());
    assert_eq!(gone["also_deleted"]["test_executions"], 1);
    c.ok("delete_environment", two);

    let details = c.ok(
        "update_api",
        json!({"api_id": api, "name": "renamed", "base_url": other_url, "description": "d"}),
    );
    assert_eq!(details["effective_base_url"], *other_url);
    assert_eq!(details["environments"], json!([]));
    c.register("shop", url);
    c.fails(
        "update_api",
        json!({"api_id": api, "name": "shop"}),
        "already exists",
    );
}

#[test]
fn document_behind_a_login() {
    let shop = Shop::new();
    let (c, api) = (&shop.c, &shop.api);
    c.fails("discover_api", shop.private_spec(), "configure_auth");
    shop.set_key();
    assert_eq!(
        c.ok("discover_api", shop.private_spec())["endpoint_count"],
        6
    );
    assert_eq!(
        c.ok("refresh_api_schema", json!({"api_id": api}))["changed"],
        false
    );
    let from = |url: String| json!({"api_id": api, "spec_url": url});
    let elsewhere = format!("{}/private/openapi.json", shop.other.mock.url);
    c.fails("discover_api", from(elsewhere), "HTTP 401");
    let moved = format!("{}/moved/openapi.json", shop.mock.mock.url);
    c.fails("discover_api", from(moved), "HTTP 302");
    assert!(shop.other.log().iter().all(|(_, _, key)| key.is_none()));
}

#[test]
fn coverage() {
    let shop = Shop::new();
    let (c, api) = (&shop.c, &shop.api);
    shop.set_key();
    c.ok("discover_api", shop.private_spec());
    let coverage = || c.ok("get_test_coverage", json!({"api_id": api}));
    let empty = coverage();
    assert_eq!(
        (&empty["endpoints"], &empty["tested"]),
        (&json!(6), &json!(0))
    );
    assert_eq!(empty["coverage_percent"], 0.0);

    let drafts = c.ok(
        "generate_test_cases",
        json!({"api_id": api, "endpoints": ["GET /items"], "test_types": ["happy_path", "security"]}),
    );
    let mut cases = each(&drafts["test_cases"], "draft_id");
    let by_url = [
        step("DELETE", "/v1/items/{{id}}?x=1", &[]),
        get("/nowhere", &[]),
        step("POST", "/v1/login", &[]),
    ];
    cases.push(case(api, "by url", &by_url));
    cases.push(case(api, "off", &[get("/v1/health", &[])]));
    let setup = case(api, "setup", &[step("POST", "/v1/items", &[])]);
    cases.push(with(setup, json!({"phase": "setup"})));
    let suite = shop.save(&cases);
    let off = &named(&suite["test_cases"], "off")["test_case_id"];
    c.ok(
        "update_test_case",
        json!({"test_case_id": off, "is_enabled": false}),
    );
    let report = coverage();
    assert_eq!(
        report["fully_tested"],
        json!(["GET /items", "DELETE /items/{id}"])
    );
    assert_eq!(each(&report["partly_tested"], "endpoint"), ["POST /login"]);
    let untested: BTreeSet<_> = list(&report["untested"]).iter().map(text).collect();
    assert_eq!(
        untested,
        BTreeSet::from(["GET /health", "GET /items/{id}", "POST /items"])
    );
    assert_eq!(report["not_in_spec"], json!(["GET /nowhere"]));
    assert_eq!(report["coverage_percent"], 50.0);
}

#[test]
fn login_form_cases() {
    let shop = Shop::new();
    let (c, api) = (&shop.c, &shop.api);
    shop.set_key();
    c.ok("discover_api", shop.private_spec());
    let generate = |endpoints: &[&str], types: &[&str]| {
        c.ok(
            "generate_test_cases",
            json!({"api_id": api, "endpoints": endpoints, "test_types": types}),
        )["test_cases"]
            .take()
    };
    let made = generate(&["POST /login"], &["happy_path", "edge_case"]);
    let body = &made[0]["steps"][0]["request"]["body"];
    assert_eq!(body["username"], "{{username}}");
    assert_eq!(body["password"], "{{password}}");
    let edges: BTreeSet<_> = list(&made)[1..]
        .iter()
        .map(|case| text(&case["name"]))
        .collect();
    let expected = [
        "POST /login: body age: wrong type",
        "POST /login: body username: shorter than minLength",
        "POST /login: empty body object",
        "POST /login: missing body field password",
        "POST /login: missing body field username",
    ];
    assert_eq!(edges, BTreeSet::from(expected));
    let several = generate(
        &["DELETE /items/{id}", "GET /items"],
        &["happy_path", "security"],
    );
    let last = list(&several).last().unwrap();
    assert!(text(&last["name"]).starts_with("DELETE /items/{id}"));
}

#[test]
fn history() {
    let shop = Shop::new();
    let (c, api) = (&shop.c, &shop.api);
    let suite = shop.save(&[case(api, "a", &[get("/a", &[])])]);
    let suite_id = &suite["suite_id"];
    let run = || c.ok("run_test_suite", json!({"suite_id": suite_id}))["execution_id"].take();
    let [first, second, third] = [run(), run(), run()];
    let base = c.ok(
        "create_baseline",
        json!({"suite_id": suite_id, "execution_id": first}),
    );
    let report = c.ok("generate_test_report", json!({"execution_id": second}));
    let report = Path::new(text(&report["path"]));
    shop.send();

    let listed = c.ok("list_test_executions", json!({"api_id": api}));
    assert_eq!(
        each(&listed, "execution_id"),
        [third, second, first.clone()]
    );
    assert_eq!(each(&listed, "is_baseline"), [false, false, true]);
    let newest = c.ok("list_test_executions", json!({"api_id": api, "limit": 1}));
    assert_eq!(list(&newest).len(), 1);

    let recent = c.ok("clear_history", json!({"older_than_days": 1}));
    assert_eq!(
        (&recent["test_executions"], &recent["request_executions"]),
        (&json!(0), &json!(0))
    );
    assert!(report.exists());
    let other = c.register("other", &shop.mock.mock.url);
    let clear = |api: &Value| {
        c.ok(
            "clear_history",
            json!({"older_than_days": 0, "api_id": api}),
        )
    };
    assert_eq!(clear(&other)["test_executions"], 0);
    assert_eq!(
        clear(api),
        json!({"test_executions": 2, "request_executions": 1, "report_files": 1, "kept_for_baselines": 1})
    );
    assert!(!report.exists());
    let left = c.ok("list_test_executions", json!({"api_id": api}));
    assert_eq!(each(&left, "execution_id"), [first]);
    let compared = c.ok(
        "detect_regressions",
        json!({"current_execution_id": run(), "baseline_id": base["baseline_id"]}),
    );
    assert_eq!(compared["compared_cases"], 1);
}
