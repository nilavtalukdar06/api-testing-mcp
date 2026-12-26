use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;

use roxmltree::Document;
use serde_json::{Value, json};

use crate::mock::{Mock, Request, Response, pairs};
use crate::support::{
    Client, DataDir, case, check, each, get, list, random_id, rows, status, step, test_data, text,
    with,
};

const TOKEN: &str = "tok-SECRET-123456";
const PASSWORD: &str = r#"hunter2-"long"\secret & more"#;

fn shop() -> Mock {
    let bearer = format!("Bearer {TOKEN}");
    Mock::start(move |request| {
        let authorization = request.header("authorization");
        match &*request.path {
            "/login" => Response::json(200, json!({"data": {"access_token": TOKEN}, "id": 7}))
                .header("Set-Cookie", "sid=cookie-abc123456")
                .header("X-Req", "r-1"),
            "/redirect" => Response::json(302, json!({})).header("Location", "/nowhere"),
            "/public" => Response::json(200, json!({"auth": authorization})),
            "/form" => {
                let mut form = json!({});
                for (name, value) in pairs(&request.body) {
                    form[name] = json!(value);
                }
                Response::json(200, json!({"form": form}))
            }
            _ if authorization != Some(&bearer) => Response::json(401, json!({"error": "no"})),
            "/orders" if request.json()["userId"].is_i64() => Response::json(
                201,
                json!({"id": 99, "items": [{"k": "a"}], "ok": true, "n": 1.5, "none": null}),
            ),
            "/orders" => Response::json(422, json!({"got": request.body})),
            _ => Response::json(200, json!({"id": 99, "tags": ["a", "b"], "name": "widget"})),
        }
    })
}

fn wrong() -> [Value; 8] {
    [
        check("body.id", "equals", "99"),
        check("body.nope", "exists", Value::Null),
        check("body.id", "type", "string"),
        check("body.tags", "contains", "z"),
        check("status", "in", [201]),
        check("body.name", "not_equals", "widget"),
        check("body.nope", "equals", Value::Null),
        check("body.id", "less_than", 5),
    ]
}

fn cases(api: &Value) -> Value {
    let right = [
        status(200),
        check("status", "in", [200, 201]),
        check("status", "not_in", [500]),
        check("status", "less_than", 300),
        check("duration_ms", "less_than", 10000),
        check("headers.Content-Type", "contains", "json"),
        check("body", "type", "object"),
        check("body[\"id\"]", "type", "integer"),
        check("body.id", "equals", 99),
        check("body.id", "not_equals", "99"),
        check("body.tags[1]", "equals", "b"),
        check("body.tags", "contains", "a"),
        check("body.tags", "equals", ["a", "b"]),
        check("body.name", "contains", "dge"),
        check("body", "contains", "name"),
        check("body.nope", "exists", false),
        check("body.nope", "not_equals", "x"),
        check("body.nope", "not_in", ["x"]),
        check("body.name", "exists", Value::Null),
    ];
    let order = [
        status(201),
        check("body.n", "type", "number"),
        check("body.none", "type", "null"),
        check("body.ok", "type", "boolean"),
        check("body.items[0].k", "equals", "a"),
        check("body.items", "type", "array"),
    ];
    let sending = |mut step: Value, request: Value| {
        step["request"] = with(step["request"].take(), request);
        step
    };
    let login = with(
        sending(
            step("POST", "/login", &[status(200)]),
            json!({"body": {"password": "{{password}}"}, "use_auth": false}),
        ),
        json!({"extract": {"auth_token": "body.data.access_token", "userId": "body.id",
                           "sid": "cookies.sid", "rid": "headers.X-Req", "code": "status"}}),
    );
    let order = sending(
        step("POST", "/orders", &order),
        json!({"headers": {"Authorization": "Bearer {{auth_token}}"},
               "body": {"userId": "{{userId|json}}", "who": "{{ rid }}-{{code}}"}}),
    );
    let query = sending(
        get("/item", &[status(200)]),
        json!({"params": {"q": "{{q}}", "page": "{{page}}", "flag": true, "multi": [1, 2],
                          "raw": "x & y=#z%", "sid": "{{sid}}"}}),
    );
    let form = sending(
        step(
            "POST",
            "/form",
            &[
                check("body.form.p", "equals", "3"),
                check("body.form.s", "equals", "x y&z"),
            ],
        ),
        json!({"headers": {"Content-Type": "application/x-www-form-urlencoded"}, "use_auth": false,
               "body": {"p": "{{page}}", "s": "x y&z", "t": "{{password}}"}}),
    );
    let malformed = sending(
        step("POST", "/orders", &[status(422)]),
        json!({"headers": {"Content-Type": "application/json"}, "body": "{\"unterminated\": "}),
    );
    let public = get("/public", &[check("body.auth", "equals", Value::Null)]);
    let refused = get("/item", &[check("status", "in", [401, 403])]);
    let no_auth = json!({"use_auth": false});
    let bad_token = json!({"use_auth": false, "headers": {"Authorization": "Bearer nope"}});
    let typed = json!({"headers": {"X-Note": PASSWORD}});
    let security = json!({"test_type": "security"});
    json!([
        case(api, "operators pass", &[get("/item", &right)]),
        case(api, "operators fail", &[get("/item", &wrong())]),
        case(api, "chain", &[login, order, query]),
        with(
            case(api, "no credentials", &[sending(refused, no_auth.clone())]),
            security.clone()
        ),
        with(
            case(
                api,
                "bad token",
                &[sending(get("/item", &[status(401)]), bad_token)]
            ),
            security
        ),
        case(api, "public", &[sending(public, no_auth)]),
        case(api, "redirect", &[get("/redirect", &[status(302)])]),
        case(api, "implicit", &[get("/item", &[])]),
        case(api, "form", &[form]),
        case(api, "malformed", &[malformed]),
        case(
            api,
            "typed secret",
            &[sending(get("/item", &[status(200)]), typed)]
        ),
    ])
}

fn essence(request: &Request) -> String {
    let body = match &*request.path {
        "/form" => json!(pairs(&request.body)),
        _ if request.json().is_null() => json!(request.body),
        _ => request.json(),
    };
    let authorization = request.header("authorization");
    format!(
        "{} {} {:?} {body} {authorization:?}",
        request.method, request.path, request.query
    )
}

fn run_with_newman(collection: &Path, mock: &Mock, ours: &[Request]) {
    let report = collection.with_extension("newman");
    let before = mock.log().len();
    let started = Command::new("newman")
        .arg("run")
        .arg(collection)
        .args(["--env-var", &format!("auth_token={TOKEN}")])
        .args(["--env-var", &format!("password={PASSWORD}")])
        .args(["--reporters", "json", "--reporter-json-export"])
        .arg(&report)
        .output();
    if started.is_err() {
        eprintln!("Newman is not installed, so the exported collection was not run.");
        return;
    }
    let report: Value = serde_json::from_str(&fs::read_to_string(report).unwrap()).unwrap();
    let mut failed: Vec<String> = list(&report["run"]["failures"])
        .iter()
        .map(|failure| {
            let words = text(&failure["error"]["test"]).split(' ');
            words.take(2).collect::<Vec<_>>().join(" ")
        })
        .collect();
    let mut expected: Vec<String> = wrong()
        .iter()
        .map(|check| format!("{} {}", text(&check["field"]), text(&check["operator"])))
        .collect();
    failed.sort();
    expected.sort();
    assert_eq!(failed, expected);
    assert!(report["run"]["stats"]["assertions"]["total"].as_i64() > Some(40));
    let theirs: Vec<_> = mock.log()[before..].iter().map(essence).collect();
    assert_eq!(theirs, ours.iter().map(essence).collect::<Vec<_>>());
}

#[test]
fn collections_and_results() {
    let (root, mock) = (DataDir::new(), shop());
    let c = Client::start(&root);
    let api = c.register("shop", &mock.url);
    c.ok(
        "set_request_variables",
        json!({"api_id": api, "variables": {"password": PASSWORD}}),
    );
    c.ok(
        "set_request_variables",
        json!({"api_id": api, "variables": {"page": "3", "q": "a b&c=d"}, "secret": false}),
    );
    let auth = |auth_type: &str, credentials: Value| {
        c.ok(
            "configure_auth",
            json!({"api_id": api, "auth_type": auth_type, "credentials": credentials}),
        );
    };
    auth("bearer", json!({"token": TOKEN}));
    let suite = c.ok(
        "save_test_suite",
        json!({"name": "Export / demo!", "test_cases": cases(&api)}),
    );
    let suite = json!({"suite_id": suite["suite_id"]});
    let run = c.ok("run_test_suite", suite.clone());
    for case in list(&run["test_cases"]) {
        let expected = if case["name"] == "operators fail" {
            "failed"
        } else {
            "passed"
        };
        assert_eq!(case["status"], expected, "{case}");
    }
    let ours = mock.log();
    assert_eq!(ours.len(), 13);

    let schema = fs::read_to_string(test_data("postman-collection-2.1.schema.json")).unwrap();
    let schema = jsonschema::validator_for(&serde_json::from_str(&schema).unwrap()).unwrap();
    let export = || {
        let made = c.ok("export_postman_collection", suite.clone());
        let content = fs::read_to_string(text(&made["path"])).unwrap();
        let collection = serde_json::from_str(&content).unwrap();
        let errors: Vec<_> = schema
            .iter_errors(&collection)
            .map(|e| e.to_string())
            .collect();
        assert!(errors.is_empty(), "{errors:?}");
        (made, content)
    };
    let (made, content) = export();
    let escaped = json!(PASSWORD).to_string();
    for secret in [TOKEN, PASSWORD, escaped.trim_matches('"')] {
        assert!(!content.contains(secret), "{secret}");
    }
    assert_eq!(made["request_count"], 13);
    assert!(made["variables_to_set"].to_string().contains("password"));
    let path = Path::new(text(&made["path"]));
    assert!(
        path.file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("export-demo-")
    );
    run_with_newman(path, &mock, &ours);

    let token_url = format!("{}/t", mock.url);
    for (auth_type, credentials) in [
        ("api_key", json!({"key": "k3y-SECRET-777"})),
        (
            "basic",
            json!({"username": "bob", "password": "pw-SECRET-888"}),
        ),
        (
            "oauth2",
            json!({"token_url": token_url, "client_id": "c", "client_secret": "cs-SECRET-999"}),
        ),
        (
            "bearer",
            json!({"token": "{{auth_token}}", "prefix": "Token"}),
        ),
    ] {
        auth(auth_type, credentials);
        assert!(!export().1.contains("SECRET"), "{auth_type}");
    }

    let id = &run["execution_id"];
    let summary = c.ok("get_test_summary", json!({"execution_id": id}));
    assert_eq!(
        summary["test_cases"],
        json!({"total": 11, "passed": 10, "failed": 1, "skipped": 0})
    );
    assert_eq!(
        summary["steps"],
        json!({"total": 13, "passed": 12, "failed": 1, "skipped": 0})
    );
    assert_eq!(summary["pass_rate"], 90.9);
    assert_eq!(summary["assertions"]["failed"], 8);
    assert_eq!(summary["by_test_type"]["security"]["passed"], 2);
    let times = |name: &str| summary["response_times"][name].as_f64().unwrap();
    assert!(times("max_ms") >= times("average_ms") && times("average_ms") >= 0.0);
    assert_eq!(list(&summary["slowest_requests"]).len(), 5);
    assert!(summary["duration_ms"].as_f64() >= Some(0.0));
    assert_eq!(summary["regressions"], json!({}));

    let results = |format: &str| json!({"execution_id": id, "format": format});
    let made = c.ok("export_test_results", results("json"));
    let content = fs::read_to_string(text(&made["path"])).unwrap();
    assert!(!content.contains(TOKEN));
    assert_eq!(made["content_truncated"], content.chars().count() > 20_000);
    let data: Value = serde_json::from_str(&content).unwrap();
    assert_eq!(list(&data["test_cases"]).len(), 11);
    let url = text(&data["test_cases"][0]["steps"][0]["request"]["url"]);
    assert!(url.starts_with(&mock.url));
    for _ in 0..2 {
        let made = c.ok("export_test_results", results("junit"));
        let junit = Document::parse(text(&made["content"])).unwrap();
        assert_eq!(junit.root_element().attribute("tests"), Some("11"));
        assert_eq!(junit.root_element().attribute("failures"), Some("1"));
    }
    for format in ["markdown", "json", "junit"] {
        c.ok("generate_test_report", results(format));
    }
    let files = rows(
        &root.database(),
        "SELECT storage_path FROM execution_artifacts",
    );
    let different: BTreeSet<_> = files.iter().map(|row| format!("{row:?}")).collect();
    assert_eq!((files.len(), different.len()), (4, 4));

    c.fails(
        "export_postman_collection",
        json!({"suite_id": random_id()}),
        "",
    );
    c.fails(
        "export_test_results",
        json!({"execution_id": random_id(), "format": "json"}),
        "",
    );
    c.fails("export_test_results", results("csv"), "format");
    c.fails("get_test_summary", json!({"execution_id": random_id()}), "");
    assert_eq!(
        each(&c.ok("list_test_suites", json!({"api_id": api})), "name"),
        ["Export / demo!"]
    );
}
