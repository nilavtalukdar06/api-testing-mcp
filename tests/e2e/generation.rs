use serde_json::{Value, json};

use crate::mock::{Mock, Response};
use crate::support::{Client, DataDir, case, count, each, get, list, named, random_id, text, with};

const TOKEN: &str = "tok-123456789";

fn spec() -> Value {
    let schema = |name: &str| json!({"$ref": format!("#/components/schemas/{name}")});
    let body = |schema: Value| json!({"required": true, "content": {"application/json": {"schema": schema}}});
    let answer = |schema: Value| json!({"description": "ok", "content": {"application/json": {"schema": schema}}});
    json!({
        "openapi": "3.0.3",
        "info": {"title": "Shop", "version": "1"},
        "servers": [{"url": "/api"}],
        "security": [{"bearer": []}],
        "components": {
            "securitySchemes": {"bearer": {"type": "http", "scheme": "bearer"}},
            "schemas": {
                "Creds": {"type": "object", "required": ["email", "password"], "properties": {
                    "email": {"type": "string", "format": "email"},
                    "password": {"type": "string", "minLength": 8, "maxLength": 20}}},
                "User": {"type": "object", "required": ["id"], "properties": {
                    "id": {"type": "integer"}, "email": {"type": "string"}, "boss": schema("User")}},
                "NewOrder": {"type": "object", "required": ["userId", "qty"], "additionalProperties": false, "properties": {
                    "userId": {"type": "integer"},
                    "qty": {"type": "integer", "minimum": 1, "maximum": 5},
                    "note": {"type": "string", "nullable": true},
                    "kind": {"enum": ["a", "b"]},
                    "tags": {"type": "array", "minItems": 1, "items": {"type": "string"}}}},
                "Order": {"type": "object", "required": ["id"], "properties": {"id": {"type": "integer"}}}
            }
        },
        "paths": {
            "/users": {
                "post": {"security": [], "requestBody": body(schema("Creds")), "responses": {"201": answer(schema("User"))}},
                "get": {"responses": {"200": answer(json!({"type": "array", "items": schema("User")}))}}
            },
            "/auth/login": {"post": {"security": [], "requestBody": body(schema("Creds")), "responses": {"200": answer(json!({
                "type": "object", "properties": {"data": {"type": "object", "properties": {"access_token": {"type": "string"}}}}}))}}},
            "/orders": {"post": {
                "summary": "Create an order", "requestBody": body(schema("NewOrder")),
                "responses": {"201": answer(schema("Order")), "409": {"description": "dup"}, "422": {"description": "bad"}}}},
            "/orders/{id}": {
                "parameters": [{"name": "id", "in": "path", "required": true, "schema": {"type": "integer"}}],
                "get": {"parameters": [{"name": "expand", "in": "query", "required": true, "schema": {"type": "boolean"}}],
                        "responses": {"200": answer(schema("Order"))}},
                "delete": {"responses": {"204": {"description": "x"}}}
            }
        }
    })
}

fn shop() -> Mock {
    let bearer = format!("Bearer {TOKEN}");
    Mock::start(move |request| match (&*request.method, &*request.path) {
        (_, "/openapi.json") => Response::json(200, spec()),
        ("POST", "/api/users") => Response::json(201, json!({"id": 7})),
        (_, "/api/auth/login") => Response::json(200, json!({"data": {"access_token": TOKEN}})),
        _ if request.header("authorization") != Some(&bearer) => Response::json(401, json!({})),
        ("POST", "/api/orders") => {
            let valid = request.json()["userId"].is_i64();
            Response::json(if valid { 201 } else { 422 }, json!({"id": 99}))
        }
        _ => Response::json(200, json!({"id": 99})),
    })
}

fn title(draft: &Value) -> &str {
    text(&draft["name"]).split_once(": ").unwrap().1
}

#[test]
fn drafts_for_endpoints() {
    let (root, mock) = (DataDir::new(), shop());
    let c = Client::start(&root);
    let api = c.register("shop", &mock.url);
    let generate = |endpoints: Value, types: &[&str]| {
        c.ok(
            "generate_test_cases",
            json!({"api_id": api, "endpoints": endpoints, "test_types": types}),
        )
    };
    let unknown = |endpoint: &str| json!({"api_id": api, "endpoints": [endpoint], "test_types": ["happy_path"]});
    c.fails("generate_test_cases", unknown("GET /users"), "discover_api");
    c.ok("discover_api", json!({"api_id": api}));
    let ids = c.endpoints(&api);
    let inspected = c.ok(
        "inspect_endpoint",
        json!({"api_id": api, "method": "post", "path": "/orders"}),
    );
    assert_eq!(inspected["endpoint_id"], ids["POST /orders"]);

    let happy = generate(
        json!(["post /orders", ids["GET /orders/{id}"]]),
        &["happy_path"],
    );
    let request = |i: usize| &happy["test_cases"][i]["steps"][0]["request"];
    assert_eq!(request(0)["url"], "/api/orders");
    assert_eq!(request(0)["body"], json!({"userId": 1, "qty": 1}));
    assert_eq!(request(1)["url"], "/api/orders/{{id}}");
    assert_eq!(request(1)["params"], json!({"expand": true}));
    assert_eq!(happy["test_cases"][1]["requires_variables"], json!(["id"]));

    let edges = c.ok(
        "generate_edge_cases",
        json!({"endpoint_id": ids["POST /orders"]}),
    );
    let edge = |name: &str| {
        let drafts = list(&edges["test_cases"]);
        let found = drafts.iter().find(|draft| title(draft) == name);
        &found.unwrap_or_else(|| panic!("no {name}"))["steps"][0]
    };
    for name in [
        "body qty: above maximum",
        "body qty: at maximum",
        "body kind: value outside the enum",
        "body tags: fewer than minItems",
        "unexpected body field",
        "malformed JSON body",
        "body userId: null",
    ] {
        edge(name);
    }
    assert_eq!(
        edge("body qty: below minimum")["request"]["body"],
        json!({"userId": 1, "qty": 0})
    );
    assert_eq!(
        edge("missing body field qty")["assertions"][0],
        json!({"field": "status", "operator": "in", "expected": [400, 422]})
    );

    let security = c.ok(
        "generate_security_tests",
        json!({"endpoint_id": ids["GET /orders/{id}"]}),
    );
    assert_eq!(list(&security["test_cases"]).len(), 6);
    let public = c.ok(
        "generate_security_tests",
        json!({"endpoint_id": ids["POST /users"]}),
    );
    assert!(list(&public["test_cases"]).is_empty() && !list(&public["notes"]).is_empty());

    let all: Vec<&Value> = ids.values().collect();
    let many = generate(json!(all), &["happy_path", "edge_case", "security"]);
    assert_eq!(list(&many["test_cases"]).len(), 60);
    assert!(many["notes"].to_string().contains("Returned 60 of"));
    c.fails("generate_test_cases", unknown("GET /nope"), "GET /nope");
    c.fails(
        "generate_edge_cases",
        json!({"endpoint_id": random_id()}),
        "",
    );
}

#[test]
fn workflows_and_suites() {
    let (root, mock) = (DataDir::new(), shop());
    let c = Client::start(&root);
    let api = c.register("shop", &mock.url);
    c.ok("discover_api", json!({"api_id": api}));
    let workflow = |description: &str| json!({"api_id": api, "workflow_description": description});

    let made = c.ok(
        "generate_workflow_tests",
        workflow("Sign up a user, then the user logs in, create an order and get the order, finally delete the order"),
    );
    let flow = &made["test_cases"][0];
    let steps = list(&flow["steps"]);
    let requests: Vec<_> = steps
        .iter()
        .map(|step| {
            (
                text(&step["request"]["method"]),
                text(&step["request"]["url"]),
            )
        })
        .collect();
    assert_eq!(
        requests,
        [
            ("POST", "/api/users"),
            ("POST", "/api/auth/login"),
            ("POST", "/api/orders"),
            ("GET", "/api/orders/{{order_id}}"),
            ("DELETE", "/api/orders/{{order_id}}"),
        ]
    );
    assert_eq!(flow["requires_variables"], json!(["email", "password"]));
    assert_eq!(steps[2]["request"]["body"]["userId"], "{{userId|json}}");
    assert!(steps[0]["extract"]["userId"].is_string());
    let listed = c.ok(
        "generate_workflow_tests",
        workflow("1. POST /orders\n2. GET /orders/{id}"),
    );
    assert_eq!(
        listed["test_cases"][0]["steps"][0]["extract"],
        json!({"order_id": "body.id"})
    );
    c.fails("generate_workflow_tests", workflow("launch the rocket"), "");

    c.ok(
        "set_request_variables",
        json!({"api_id": api, "variables": {"email": "a@b.test", "password": "password-123"}}),
    );
    for step in steps {
        let request = with(step["request"].clone(), json!({"api_id": api}));
        let sent = c.ok("execute_request", request);
        assert!(
            sent["status_code"] == 200 || sent["status_code"] == 201,
            "{sent}"
        );
        if step["extract"]
            .as_object()
            .is_some_and(|extract| !extract.is_empty())
        {
            c.ok(
                "extract_response_variables",
                json!({"execution_id": sent["execution_id"], "mappings": step["extract"]}),
            );
        }
    }

    let happy = c.ok(
        "generate_test_cases",
        json!({"api_id": api, "endpoints": ["POST /orders", "GET /orders/{id}"], "test_types": ["happy_path"]}),
    );
    let happy = list(&happy["test_cases"]);
    let edited = with(happy[0].clone(), json!({"name": "edited by hand"}));
    let manual = with(
        case(&api, "manual", &[get("/api/users", &[])]),
        json!({"test_type": "edge_case"}),
    );
    let save = |name: &str, cases: Value| json!({"name": name, "test_cases": cases});
    let suite = c.ok(
        "save_test_suite",
        save(
            "smoke",
            json!([happy[1]["draft_id"], flow["draft_id"], edited, manual]),
        ),
    );
    assert_eq!(
        (&suite["test_case_count"], &suite["step_count"]),
        (&json!(4), &json!(8))
    );
    assert_eq!(
        suite["test_types"],
        json!({"happy_path": 3, "edge_case": 1})
    );
    named(&suite["test_cases"], "edited by hand");
    let suites = |api: &Value| each(&c.ok("list_test_suites", json!({"api_id": api})), "name");
    assert_eq!(suites(&api), ["smoke"]);

    let other = c.register("other", &mock.url);
    let elsewhere = |case: &Value| with(case.clone(), json!({"api_id": other}));
    c.fails("save_test_suite", save("smoke", json!([manual])), "smoke");
    c.fails(
        "save_test_suite",
        save("x", json!(["draft-nope"])),
        "draft-nope",
    );
    c.fails("save_test_suite", save("x", json!([])), "test_cases");
    c.fails(
        "save_test_suite",
        save("x", json!([manual, elsewhere(&manual)])),
        "same API",
    );
    c.fails(
        "save_test_suite",
        save("x", json!([elsewhere(&happy[0])])),
        "",
    );
    assert!(suites(&other).is_empty());

    let db = root.database();
    let counts = || ["test_suites", "test_cases", "test_steps"].map(|table| count(&db, table));
    assert_eq!(counts(), [1, 4, 8]);
    assert!(count(&db, "assertions") > 8);
    c.ok("unregister_api", json!({"api_id": api}));
    assert_eq!(counts(), [0, 0, 0]);
    assert_eq!((count(&db, "assertions"), count(&db, "endpoints")), (0, 0));
}
