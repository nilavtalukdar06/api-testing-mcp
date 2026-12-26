use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::mock::{Mock, Response};
use crate::support::{
    Client, DataDir, NOWHERE, case, check, each, get, list, random_id, status, text,
};

struct Shop {
    c: Client,
    api: Value,
    mock: Mock,
    spec: Arc<Mutex<Value>>,
    maybe: Arc<Mutex<Value>>,
    _root: DataDir,
}

impl Shop {
    fn new(spec: Value) -> Shop {
        let spec = Arc::new(Mutex::new(spec));
        let maybe = Arc::new(Mutex::new(Value::Null));
        let logins = AtomicU64::new(0);
        let (served, answer) = (spec.clone(), maybe.clone());
        let mock = Mock::start(move |request| match &*request.path {
            "/openapi.json" => Response::json(200, served.lock().unwrap().clone()),
            "/api/users/1" => Response::json(
                200,
                json!({"id": 1, "name": "a", "nick": null, "score": 1, "boss": null, "mail": "a@b.co"}),
            ),
            "/api/users/2" => Response::json(
                200,
                json!({"id": "1", "nick": 5, "score": 0, "boss": {"id": 2}, "mail": "nope"}),
            ),
            "/api/users/me" => Response::json(200, json!([])),
            "/api/users/404" => Response::json(404, json!({})),
            "/api/users/500" => Response::json(500, json!({})),
            "/api/text" => Response::new(200, "text/plain", "hi"),
            "/api/empty" => Response::empty(204),
            "/api/maybe" => Response::json(200, answer.lock().unwrap().clone()),
            "/api/login" => {
                let n = logins.fetch_add(1, Ordering::Relaxed);
                let body =
                    json!({"token": "tok-SECRET-123456", "n": n, "items": [{"id": n, "k": "v"}]});
                Response::json(200, body).header("X-Request-Id", &n.to_string())
            }
            _ => Response::json(200, json!({})),
        });
        let root = DataDir::new();
        let c = Client::start(&root);
        let api = c.register("shop", &mock.url);
        Shop {
            c,
            api,
            mock,
            spec,
            maybe,
            _root: root,
        }
    }

    #[track_caller]
    fn send(&self, method: &str, url: &str) -> Value {
        let request = json!({"method": method, "url": url, "api_id": self.api});
        self.c.ok("execute_request", request)["execution_id"].take()
    }

    #[track_caller]
    fn contract(&self, method: &str, url: &str) -> Value {
        let id = self.send(method, url);
        self.c.ok(
            "validate_api_contract",
            json!({"api_id": self.api, "execution_id": id}),
        )
    }

    fn publish(&self, spec: Value) {
        *self.spec.lock().unwrap() = spec;
        self.c.ok("refresh_api_schema", json!({"api_id": self.api}));
    }
}

fn answer(media_type: &str, schema: Value) -> Value {
    json!({"description": "ok", "content": {media_type: {"schema": schema}}})
}

fn openapi_30() -> Value {
    let user = json!({"$ref": "#/components/schemas/User"});
    json!({
        "openapi": "3.0.3",
        "info": {"title": "t", "version": "1"},
        "servers": [{"url": "/api"}],
        "components": {"schemas": {"User": {"type": "object", "required": ["id", "name", "pw"], "properties": {
            "id": {"type": "integer"}, "name": {"type": "string"}, "pw": {"type": "string", "writeOnly": true},
            "nick": {"type": "string", "nullable": true},
            "score": {"type": "number", "minimum": 0, "exclusiveMinimum": true},
            "boss": {"allOf": [user], "nullable": true}, "mail": {"type": "string", "format": "email"}}}}},
        "paths": {
            "/users/{id}": {"get": {"responses": {
                "200": answer("application/json", user), "4XX": answer("application/json", json!({"type": "object"}))}}},
            "/users/me": {"get": {"responses": {"200": answer("application/json", json!({"type": "array"}))}}},
            "/text": {"get": {"responses": {"200": answer("text/plain", json!({"type": "string"}))}}},
            "/empty": {"delete": {"responses": {"204": {"description": "x"}}}},
            "/maybe": {"get": {"responses": {"200": answer(
                "application/json", json!({"type": "object", "nullable": true, "required": ["a"]}))}}}
        }
    })
}

#[test]
fn contract() {
    let shop = Shop::new(openapi_30());
    let c = &shop.c;
    let first = shop.send("GET", "/api/users/1");
    let against = |api: &Value| json!({"api_id": api, "execution_id": first});
    c.fails("validate_api_contract", against(&shop.api), "discover_api");
    c.ok("discover_api", json!({"api_id": shop.api}));

    let good = shop.contract("GET", "/api/users/1");
    assert_eq!(good["valid"], true, "{good}");
    assert_eq!(good["endpoint"], "GET /users/{id}");
    let bad = shop.contract("GET", "/api/users/2");
    assert_eq!(bad["valid"], false);
    let locations = each(&bad["violations"], "location");
    for location in [
        "body",
        "body.id",
        "body.nick",
        "body.score",
        "body.boss",
        "body.mail",
    ] {
        assert!(locations.contains(&json!(location)), "{location}: {bad}");
    }
    assert!(
        !bad["violations"].to_string().contains("'pw'"),
        "it is write-only"
    );
    let me = shop.contract("GET", "/api/users/me");
    assert_eq!(
        (&me["valid"], &me["endpoint"]),
        (&json!(true), &json!("GET /users/me"))
    );
    assert_eq!(shop.contract("GET", "/api/users/404")["valid"], true);
    let undocumented = shop.contract("GET", "/api/users/500");
    assert_eq!(undocumented["violations"][0]["rule"], "status");
    let plain = shop.contract("GET", "/api/text");
    assert!(plain["valid"] == true && !list(&plain["warnings"]).is_empty());
    let empty = shop.contract("DELETE", "/api/empty");
    assert!(empty["valid"] == true && list(&empty["warnings"]).is_empty());
    let unknown = shop.contract("GET", "/api/nope");
    assert_eq!(
        (&unknown["valid"], &unknown["endpoint"]),
        (&json!(false), &Value::Null)
    );
    assert_eq!(unknown["violations"][0]["rule"], "endpoint");

    let maybe = |body: Value| {
        *shop.maybe.lock().unwrap() = body;
        shop.contract("GET", "/api/maybe")
    };
    assert_eq!(maybe(Value::Null)["valid"], true);
    assert!(text(&maybe(json!({}))["violations"][0]["message"]).contains("'a'"));

    shop.publish(json!({
        "openapi": "3.1.0",
        "info": {"title": "t", "version": "2"},
        "components": {"schemas": {"N": {"type": ["string", "null"]}}},
        "paths": {"/api/maybe": {"get": {"responses": {"default": answer("application/json",
            json!({"type": "object", "properties": {"a": {"$ref": "#/components/schemas/N"}}}))}}}}
    }));
    assert_eq!(maybe(json!({"a": null}))["valid"], true);
    assert_eq!(
        maybe(json!({"a": 1}))["violations"][0]["location"],
        "body.a"
    );

    shop.publish(json!({
        "swagger": "2.0",
        "info": {"title": "t", "version": "3"},
        "basePath": "/api",
        "definitions": {"U": {"type": "object", "required": ["id"], "properties": {"id": {"type": "string"}}}},
        "paths": {"/users/{id}": {"get": {"produces": ["application/json"],
            "responses": {"200": {"description": "ok", "schema": {"$ref": "#/definitions/U"}}}}}}
    }));
    let old = shop.contract("GET", "/api/users/1");
    assert_eq!(old["violations"][0]["location"], "body.id");

    let other = c.register("other", &shop.mock.url);
    c.fails("validate_api_contract", against(&other), "");
}

#[test]
fn schemas_and_assertions() {
    let shop = Shop::new(Value::Null);
    let c = &shop.c;
    let user = shop.send("GET", "/api/users/1");
    let against = |schema: Value| json!({"execution_id": user, "schema": schema});
    let checked = c.ok(
        "validate_response_schema",
        against(json!({"type": "object", "required": ["id"],
                       "properties": {"id": {"type": "integer"}, "name": {"$ref": "#/$defs/s"}},
                       "$defs": {"s": {"type": "string", "maxLength": 0}}})),
    );
    assert_eq!(checked["valid"], false);
    assert_eq!(checked["errors"][0]["location"], "body.name");
    assert_eq!(checked["errors"][0]["rule"], "maxLength");
    let valid = c.ok(
        "validate_response_schema",
        against(json!({"type": "object"})),
    );
    assert_eq!(valid["valid"], true);
    let before = shop.mock.log().len();
    let remote = json!({"$ref": format!("{}/remote.json", shop.mock.url)});
    c.fails("validate_response_schema", against(remote), "");
    assert_eq!(shop.mock.log().len(), before, "a remote schema was fetched");
    c.fails(
        "validate_response_schema",
        against(json!({"type": "nonsense"})),
        "",
    );
    c.fails(
        "validate_response_schema",
        json!({"execution_id": random_id(), "schema": {}}),
        "",
    );
    let plain =
        json!({"execution_id": shop.send("GET", "/api/text"), "schema": {"type": "string"}});
    assert_eq!(
        c.ok("validate_response_schema", plain)["errors"][0]["rule"],
        "json"
    );

    let asserting =
        |id: &Value, assertions: &[Value]| json!({"execution_id": id, "assertions": assertions});
    let result = c.ok(
        "assert_response",
        asserting(
            &user,
            &[
                status(200),
                check("body.name", "equals", "a"),
                check("duration_ms", "less_than", 5000),
                check("headers.Content-Type", "contains", "json"),
                check("body.zzz", "exists", Value::Null),
                check("body.id", "in", 5),
            ],
        ),
    );
    assert_eq!(
        (&result["failed"], &result["passed"]),
        (&json!(2), &json!(false))
    );
    assert!(text(&result["results"][4]["message"]).contains("missing"));
    c.fails("assert_response", asserting(&user, &[]), "assertions");
    let down = c.ok("execute_request", json!({"method": "GET", "url": NOWHERE}));
    c.fails(
        "assert_response",
        asserting(&down["execution_id"], &[status(200)]),
        "",
    );

    let steps = [get(
        "/api/users/1",
        &[check("duration_ms", "less_than", 5000)],
    )];
    let suite = c.ok(
        "save_test_suite",
        json!({"name": "s", "test_cases": [case(&shop.api, "c", &steps)]}),
    );
    let run = c.ok("run_test_suite", json!({"suite_id": suite["suite_id"]}));
    assert_eq!(run["passed"], 1, "{run}");
    c.fails(
        "assert_response",
        asserting(&run["execution_id"], &[status(200)]),
        "",
    );
}

#[test]
fn comparing_responses() {
    let shop = Shop::new(Value::Null);
    let c = &shop.c;
    let user = shop.send("GET", "/api/users/1");
    let logins = [(); 2].map(|_| shop.send("GET", "/api/login"));
    let compare = |other: &Value, ignore: &[&str]| {
        c.ok(
            "compare_responses",
            json!({"execution_id_1": logins[0], "execution_id_2": other, "ignore": ignore}),
        )
    };
    let compared = compare(&logins[1], &[]);
    assert_eq!(compared["identical"], false);
    let mut paths = each(&compared["body_differences"], "path");
    paths.sort_by_key(Value::to_string);
    assert_eq!(paths, ["body.items[0].id", "body.n"]);
    assert_eq!(compared["header_differences"], json!([]));
    assert_eq!(
        compare(&logins[1], &["body.n", "body.items[*].id"])["identical"],
        true
    );
    assert_eq!(compare(&logins[1], &["body"])["identical"], true);
    let compared = compare(&user, &[]);
    let change = |path: &str| {
        let differences = list(&compared["body_differences"]);
        differences.iter().find(|d| d["path"] == path).unwrap()["change"].clone()
    };
    assert_eq!(
        (change("body.token"), change("body.id")),
        (json!("removed"), json!("added"))
    );

    c.ok(
        "extract_response_variables",
        json!({"execution_id": logins[0], "mappings": {"token": "body.token"}}),
    );
    let asserted = c.ok(
        "assert_response",
        json!({"execution_id": logins[0], "assertions": [check("body.token", "equals", "x")]}),
    );
    let validated = c.ok(
        "validate_response_schema",
        json!({"execution_id": logins[0], "schema": {"properties": {"token": {"type": "integer"}}}}),
    );
    for result in [compare(&user, &[]), asserted, validated] {
        assert!(!result.to_string().contains("tok-SECRET"), "{result}");
    }
}
