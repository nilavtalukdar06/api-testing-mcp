use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use roxmltree::Document;
use serde_json::{Value, json};

use crate::mock::{Mock, Response};
use crate::support::{
    Client, DataDir, NOWHERE, case, check, count, each, get, list, named, random_id, status, text,
    with,
};

const TOKEN: &str = "tok-SECRET-123456";

fn api(changed: Arc<AtomicBool>) -> Mock {
    Mock::start(move |request| {
        let v2 = changed.load(Ordering::Relaxed);
        let (status, body) = match &*request.path {
            "/slow" => {
                thread::sleep(Duration::from_millis(500));
                (200, json!({}))
            }
            "/item" if v2 => (
                200,
                json!({"id": "1", "tags": [{"k": "x"}], "note": "now set", "stamp": "t2", "extra": 1}),
            ),
            "/item" => (
                200,
                json!({"id": 1, "name": "a", "tags": [{"k": "x", "n": 1}], "note": null, "stamp": "t1"}),
            ),
            "/grows" if v2 => (200, json!({"a": 1, "b": 2})),
            "/grows" => (200, json!({"a": 1})),
            "/breaks" if v2 => (500, json!({"error": "boom"})),
            "/breaks" => (200, json!({"ok": true})),
            "/flag" => (200, json!({"active": !v2})),
            "/admin" if v2 => (200, json!({"token": TOKEN})),
            "/admin" => (401, json!({})),
            "/stable" if v2 => (200, json!({"now": 2.5, "items": []})),
            "/stable" => (200, json!({"now": 1, "items": [{"q": 1}]})),
            "/open" => (200, json!({})),
            "/denied" => (403, json!({})),
            "/bad" => (422, json!({"detail": "no"})),
            _ => (404, json!({})),
        };
        Response::json(status, body)
    })
}

#[test]
fn regressions_failures_and_reports() {
    let changed = Arc::new(AtomicBool::new(false));
    let (root, mock) = (DataDir::new(), api(changed.clone()));
    let c = Client::start(&root);
    let api = c.register("shop", &mock.url);
    let ok = [status(200)];
    let simple = |name: &str| {
        let case = case(&api, name, &[get(&format!("/{name}"), &ok)]);
        with(case, json!({"priority": "high"}))
    };
    let flag = case(
        &api,
        "flag",
        &[get(
            "/flag",
            &[status(200), check("body.active", "equals", true)],
        )],
    );
    let admin = case(
        &api,
        "admin",
        &[get("/admin", &[check("status", "in", [401, 403])])],
    );
    let suite = c.ok(
        "save_test_suite",
        json!({"name": "reg", "test_cases": [
            simple("item"), simple("grows"), simple("breaks"),
            with(flag, json!({"priority": "medium"})),
            with(admin, json!({"test_type": "security", "priority": "critical"})),
            simple("stable")]}),
    );
    let suite_id = &suite["suite_id"];
    let id = |name: &str| named(&suite["test_cases"], name)["test_case_id"].clone();
    let run = || c.ok("run_test_suite", json!({"suite_id": suite_id}));

    let first = run();
    assert_eq!(first["passed"], 6);
    let base = c.ok(
        "create_baseline",
        json!({"suite_id": suite_id, "execution_id": first["execution_id"]}),
    );
    assert_eq!(
        (&base["case_count"], &base["excluded"]),
        (&json!(6), &json!([]))
    );
    assert!(text(&base["name"]).starts_with("reg "));
    let listed = c.ok("list_test_suites", json!({"api_id": api}));
    assert_eq!(
        each(&listed[0]["baselines"], "baseline_id"),
        [base["baseline_id"].clone()]
    );
    let compare = |run: &Value| {
        c.ok(
            "detect_regressions",
            json!({"current_execution_id": run["execution_id"], "baseline_id": base["baseline_id"]}),
        )
    };
    let analyze = |run: &Value| {
        c.ok(
            "analyze_failure",
            json!({"execution_id": run["execution_id"]}),
        )
    };

    let same = run();
    let report = compare(&same);
    assert_eq!(
        (&report["regressed"], &report["compared_cases"]),
        (&json!(false), &json!(6))
    );
    assert_eq!(analyze(&same)["summary"], "No failed test cases.");
    c.fails(
        "get_failure_details",
        json!({"test_case_id": id("item")}),
        "",
    );

    changed.store(true, Ordering::Relaxed);
    let broken = run();
    let report = compare(&broken);
    let found: BTreeSet<_> = list(&report["regressions"])
        .iter()
        .map(|r| (text(&r["name"]), text(&r["type"]), text(&r["severity"])))
        .collect();
    let expected = BTreeSet::from([
        ("admin", "status_change", "critical"),
        ("breaks", "status_change", "critical"),
        ("item", "schema_change", "high"),
        ("grows", "schema_change", "low"),
        ("flag", "behavior_change", "medium"),
    ]);
    assert_eq!(found, expected);
    assert!(!report.to_string().contains(TOKEN));
    let detail = text(&named(&report["regressions"], "item")["detail"]);
    for change in [
        "body.id was number, now string",
        "body.name was removed",
        "body.tags[].n was removed",
    ] {
        assert!(detail.contains(change), "{detail}");
    }
    assert!(!detail.contains("note"), "{detail}");
    assert_eq!(compare(&broken)["regressions"], report["regressions"]);

    assert_eq!(
        each(&analyze(&broken)["categories"], "category"),
        ["security_gap", "server_error", "response_mismatch"]
    );
    let details = c.ok("get_failure_details", json!({"test_case_id": id("breaks")}));
    assert_eq!(details["category"], "server_error");
    assert_eq!(
        details["steps"][0]["response"]["body"],
        json!({"error": "boom"})
    );
    assert_eq!(
        each(&details["history"], "status"),
        ["failed", "passed", "passed"]
    );
    assert_eq!(details["latest_status"], "failed");
    let details = c.ok("get_failure_details", json!({"test_case_id": id("admin")}));
    assert!(!details.to_string().contains(TOKEN));

    let report = |format: &str| {
        let made = c.ok(
            "generate_test_report",
            json!({"execution_id": broken["execution_id"], "format": format}),
        );
        let (path, content) = (Path::new(text(&made["path"])), text(&made["content"]));
        assert_eq!(fs::read_to_string(path).unwrap(), content);
        assert_eq!(path.parent().unwrap(), root.join("reports"));
        assert!(!content.contains(TOKEN));
        content.to_string()
    };
    assert!(report("markdown").contains("## Regressions"));
    let junit = report("junit");
    let junit = Document::parse(&junit).unwrap();
    assert_eq!(junit.root_element().attribute("tests"), Some("6"));
    assert_eq!(junit.root_element().attribute("failures"), Some("3"));
    let data: Value = serde_json::from_str(&report("json")).unwrap();
    assert_eq!(list(&data["cases"]).len(), 6);
    c.ok(
        "generate_test_report",
        json!({"execution_id": broken["execution_id"]}),
    );

    let baseline = |run: &Value| json!({"suite_id": suite_id, "execution_id": run["execution_id"], "name": "v2"});
    let partial = c.ok("create_baseline", baseline(&broken));
    assert_eq!(partial["case_count"], 3);
    assert_eq!(list(&partial["excluded"]).len(), 3);

    let single = c.ok("run_test_case", json!({"test_case_id": id("stable")}));
    let down = c.ok(
        "register_environment",
        json!({"api_id": api, "name": "down", "base_url": NOWHERE}),
    );
    c.ok(
        "switch_environment",
        json!({"api_id": api, "environment_id": down["id"]}),
    );
    let unreachable = run();
    assert_eq!(
        each(&analyze(&unreachable)["categories"], "category"),
        ["unreachable"]
    );
    let report = compare(&unreachable);
    assert!(
        !list(&report["notes"]).is_empty() && report["regressed"] == true,
        "{report}"
    );
    let report = compare(&single);
    assert_eq!(report["compared_cases"], 1);
    assert_eq!(list(&report["not_compared"]).len(), 5);

    let other = c.ok(
        "save_test_suite",
        json!({"name": "other", "test_cases": [simple("open")]}),
    );
    let other_run = c.ok("run_test_suite", json!({"suite_id": other["suite_id"]}));
    let against = |run: &Value, base: Value| json!({"current_execution_id": run["execution_id"], "baseline_id": base});
    c.fails(
        "create_baseline",
        json!({"suite_id": other["suite_id"], "execution_id": first["execution_id"]}),
        "",
    );
    c.fails("create_baseline", baseline(&unreachable), "");
    c.fails(
        "detect_regressions",
        against(&other_run, base["baseline_id"].clone()),
        "",
    );
    c.fails("detect_regressions", against(&broken, random_id()), "");
    c.fails("analyze_failure", json!({"execution_id": random_id()}), "");
    c.fails(
        "get_failure_details",
        json!({"test_case_id": random_id()}),
        "",
    );

    let db = root.database();
    assert_eq!(
        (
            count(&db, "execution_artifacts"),
            count(&db, "test_baselines")
        ),
        (3, 2)
    );
    assert!(count(&db, "regression_results") > 0);
    c.ok("unregister_api", json!({"api_id": api}));
    for table in [
        "test_baselines",
        "baseline_results",
        "regression_results",
        "execution_artifacts",
    ] {
        assert_eq!(count(&db, table), 0, "{table}");
    }
}

#[test]
fn failure_categories() {
    let (root, mock) = (DataDir::new(), api(Arc::default()));
    let c = Client::start(&root);
    let api = c.register("shop", &mock.url);
    let ok = [status(200)];
    let slow = with(get("/slow", &ok), json!({"timeout_ms": 100}));
    let extract = with(get("/open", &ok), json!({"extract": {"x": "body.id"}}));
    let accepted = case(
        &api,
        "accepted",
        &[get("/open", &[check("status", "in", [400, 422])])],
    );
    let suite = c.ok(
        "save_test_suite",
        json!({"name": "cats", "test_cases": [
            case(&api, "missing", &[get("/x/{{nope}}", &ok)]),
            case(&api, "fine", &[get("/open", &ok)]),
            case(&api, "denied", &[get("/denied", &ok)]),
            case(&api, "gone", &[get("/gone", &ok)]),
            case(&api, "refused", &[get("/bad", &ok)]),
            with(accepted, json!({"test_type": "edge_case"})),
            case(&api, "slow", &[slow]),
            case(&api, "extract", &[extract])]}),
    );
    let run = c.ok("run_test_suite", json!({"suite_id": suite["suite_id"]}));
    let analysis = c.ok(
        "analyze_failure",
        json!({"execution_id": run["execution_id"]}),
    );
    let mut found = json!({});
    for category in list(&analysis["categories"]) {
        for case in list(&category["cases"]) {
            found[text(&case["name"])] = category["category"].clone();
        }
    }
    assert_eq!(
        found,
        json!({"missing": "missing_variable", "denied": "authentication", "gone": "not_found",
               "refused": "rejected_request", "accepted": "validation_gap", "slow": "timeout",
               "extract": "extraction_failed"})
    );
}
