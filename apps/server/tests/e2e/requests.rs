use std::thread;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde_json::{Value, json};

use crate::mock::{Mock, Response};
use crate::support::{
    Client, DataDir, NOWHERE, assert_not_stored, count, each, list, random_id, text,
};

const TOKEN: &str = "tok-ABCDEF-123456";
const OAUTH_TOKEN: &str = "oauth-ZYXWVU-999999";

fn echo() -> Mock {
    Mock::start(|request| {
        match &*request.path {
        "/api/login" => Response::json(
            200,
            json!({"data": {"access_token": TOKEN, "user": {"id": 42, "a.b": "dot"}}, "items": [{"id": "it-1"}]}),
        )
        .header("Set-Cookie", "sid=cookie-abc123456; Path=/")
        .header("X-Request-Id", "req-1"),
        "/oauth/token" => Response::json(200, json!({"access_token": OAUTH_TOKEN, "expires_in": 3600})),
        "/api/redirect" => Response::json(302, json!({})).header("Location", "http://example.invalid/"),
        "/api/big" => Response::json(200, json!({"x": "a".repeat(1_200_000)})),
        "/api/bin" => Response::new(200, "application/octet-stream", [0, 1, 2]),
        "/api/slow" => {
            thread::sleep(Duration::from_secs(1));
            Response::json(200, json!({}))
        }
        path => Response::json(
            200,
            json!({"method": request.method, "path": path, "query": request.query_lists(),
                   "headers": request.headers, "body": request.body}),
        ),
    }
    })
}

struct Shop {
    c: Client,
    api: Value,
    mock: Mock,
    root: DataDir,
}

impl Shop {
    fn new() -> Shop {
        let (root, mock) = (DataDir::new(), echo());
        let c = Client::start(&root);
        let api = c.register("shop", &format!("{}/api", mock.url));
        Shop { c, api, mock, root }
    }

    #[track_caller]
    fn get(&self, url: &str) -> Value {
        self.c.ok(
            "execute_request",
            json!({"method": "GET", "url": url, "api_id": self.api}),
        )
    }

    #[track_caller]
    fn auth(&self, auth_type: &str, credentials: Value) {
        self.c.ok(
            "configure_auth",
            json!({"api_id": self.api, "auth_type": auth_type, "credentials": credentials}),
        );
    }
}

#[test]
fn requests_without_an_api() {
    let (root, mock) = (DataDir::new(), echo());
    let c = Client::start(&root);
    let sent = c.ok(
        "execute_request",
        json!({"method": "get", "url": format!("{}/echo?a=1", mock.url),
               "params": {"b": [2, 3], "f": true}, "body": {"k": "{{literal}}"},
               "headers": {"Authorization": "Bearer caller-own-token"}}),
    );
    let echoed = &sent["response_body"];
    assert_eq!(
        echoed["query"],
        json!({"a": ["1"], "b": ["2", "3"], "f": ["true"]})
    );
    assert_eq!(echoed["body"], r#"{"k": "{{literal}}"}"#);
    assert!(sent.get("request_headers").is_none());
    let details = c.ok(
        "get_execution_details",
        json!({"execution_id": sent["execution_id"]}),
    );
    assert_eq!(details["request_headers"]["Authorization"], "***");
    c.fails(
        "extract_response_variables",
        json!({"execution_id": sent["execution_id"], "mappings": {"a": "body.path"}}),
        "",
    );

    let post = c.ok(
        "execute_request",
        json!({"method": "post", "url": format!("{}/echo", mock.url)}),
    );
    assert_eq!(post["response_body"]["headers"]["content-length"], "0");

    c.fails(
        "execute_request",
        json!({"method": "GET", "url": "/relative"}),
        "",
    );
    c.fails(
        "get_execution_details",
        json!({"execution_id": random_id()}),
        "",
    );
    assert_not_stored(&root.database(), &["caller-own-token"]);
}

#[test]
fn values_are_extracted_and_masked() {
    let shop = Shop::new();
    let (c, api) = (&shop.c, &shop.api);
    let login = c.ok(
        "execute_request",
        json!({"method": "POST", "url": "/login", "api_id": api}),
    );
    assert_eq!(
        (&login["status_code"], &login["environment"]),
        (&json!(200), &Value::Null)
    );
    let id = &login["execution_id"];
    for (mappings, message) in [
        (
            json!({"ok": "body.items[0].id", "nope": "body.data.missing"}),
            "nope",
        ),
        (json!({"x": "nonsense.path"}), "nonsense"),
    ] {
        let arguments = json!({"execution_id": id, "mappings": mappings});
        c.fails("extract_response_variables", arguments, message);
    }
    let saved = c.ok(
        "extract_response_variables",
        json!({"execution_id": id, "secret": null, "mappings": {
            "access_token": "body.data.access_token", "user_id": "$.data.user.id",
            "dot": "body.data.user[\"a.b\"]", "item": "body.items[0].id",
            "rid": "headers.X-Request-Id", "sid": "cookies.sid", "code": "status"}}),
    );
    assert_eq!(saved["environment"], "default");
    let secret = |key: &str| {
        let variables = list(&saved["variables"]);
        variables.iter().find(|v| v["key"] == key).unwrap()["is_secret"] == true
    };
    assert!(secret("access_token") && secret("sid") && !secret("user_id"));
    let details = c
        .ok("get_execution_details", json!({"execution_id": id}))
        .to_string();
    assert!(!details.contains(TOKEN) && !details.contains("cookie-abc123456"));

    shop.auth("bearer", json!({"token": "{{access_token}}"}));
    let sent = c.ok(
        "execute_request",
        json!({"method": "GET", "url": "users/{{user_id}}", "api_id": api,
               "params": {"q": "{{item}}"}, "headers": {"X-T": "{{access_token}}"}}),
    );
    let echoed = &sent["response_body"];
    assert_eq!(echoed["path"], "/api/users/42");
    assert_eq!(echoed["query"], json!({"q": ["it-1"]}));
    assert_eq!(echoed["headers"]["authorization"], "Bearer ***");
    assert_eq!(echoed["headers"]["x-t"], "***");
    assert!(!sent.to_string().contains(TOKEN));
    assert_eq!(shop.mock.last().header("x-t"), Some(TOKEN));

    c.ok(
        "set_request_variables",
        json!({"api_id": api, "variables": {"page": "2"}, "secret": false}),
    );
    let form = c.ok(
        "execute_request",
        json!({"method": "POST", "url": "/x", "api_id": api, "body": {"p": "{{page}}"},
               "headers": {"Content-Type": "application/x-www-form-urlencoded"}}),
    );
    assert_eq!(form["response_body"]["body"], "p=2");
    c.fails(
        "execute_request",
        json!({"method": "GET", "url": "/x/{{nope}}", "api_id": api}),
        "nope",
    );

    for url in [
        "http://example.invalid/steal",
        "http://127.0.0.1:1/?t={{access_token}}",
    ] {
        c.fails(
            "execute_request",
            json!({"method": "GET", "url": url, "api_id": api}),
            "",
        );
    }
    assert_eq!(shop.get("/redirect")["status_code"], 302);

    let db = shop.root.database();
    assert_not_stored(&db, &[TOKEN, "cookie-abc123456"]);
    c.ok("unregister_api", json!({"api_id": api}));
    assert_eq!(count(&db, "request_executions WHERE api_id IS NOT NULL"), 0);
    for table in ["auth_profiles", "environments", "environment_variables"] {
        assert_eq!(count(&db, table), 0, "{table}");
    }
}

#[test]
fn every_kind_of_credentials() {
    let shop = Shop::new();
    let (c, api) = (&shop.c, &shop.api);
    let authorization = |sent: &Value| sent["response_body"]["headers"]["authorization"].clone();

    shop.auth("bearer", json!({"token": TOKEN}));
    let request = |fields: Value| {
        let base = json!({"method": "GET", "url": "/x", "api_id": api});
        c.ok("execute_request", crate::support::with(base, fields))
    };
    assert_eq!(authorization(&request(json!({}))), "Bearer ***");
    assert_eq!(
        authorization(&request(json!({"use_auth": false}))),
        Value::Null
    );
    let own = request(json!({"headers": {"authorization": "Bearer mine"}}));
    assert_eq!(authorization(&own), "Bearer mine");

    shop.auth(
        "api_key",
        json!({"key": "k3y-SECRET-777", "name": "api_key", "in": "query"}),
    );
    let sent = shop.get("/x");
    assert_eq!(sent["response_body"]["query"], json!({"api_key": ["***"]}));
    assert!(!sent.to_string().contains("k3y-SECRET"));
    assert_eq!(
        shop.mock.last().query_lists(),
        json!({"api_key": ["k3y-SECRET-777"]})
    );

    shop.auth(
        "basic",
        json!({"username": "bob", "password": "hunter2-long"}),
    );
    assert_eq!(authorization(&shop.get("/x")), "Basic ***");
    let basic = format!("Basic {}", BASE64_STANDARD.encode("bob:hunter2-long"));
    assert_eq!(shop.mock.last().header("authorization"), Some(&*basic));

    let token_url = format!("{}/oauth/token", shop.mock.url);
    shop.auth(
        "oauth2",
        json!({"token_url": token_url, "client_id": "cid", "client_secret": "csecret-123456"}),
    );
    for _ in 0..2 {
        let sent = shop.get("/x");
        assert_eq!(authorization(&sent), "Bearer ***");
        assert!(!sent.to_string().contains(OAUTH_TOKEN));
    }
    let log = shop.mock.log();
    assert_eq!(log.iter().filter(|r| r.path == "/oauth/token").count(), 1);

    c.fails(
        "configure_auth",
        json!({"api_id": api, "auth_type": "basic",
               "credentials": {"username": "bob", "pasword": "zzz-very-secret"}}),
        "pasword",
    );
    shop.auth("none", json!({}));
    assert_eq!(authorization(&shop.get("/x")), Value::Null);

    let secrets = [
        TOKEN,
        OAUTH_TOKEN,
        "k3y-SECRET-777",
        "hunter2-long",
        "csecret-123456",
        &basic,
    ];
    assert_not_stored(&shop.root.database(), &secrets);
}

#[test]
fn unusual_responses_and_batches() {
    let shop = Shop::new();
    let (c, api) = (&shop.c, &shop.api);
    let big = shop.get("/big");
    assert_eq!(big["body_truncated"], true);
    assert_eq!(text(&big["response_body"]).len(), 20_000);
    let id = &big["execution_id"];
    c.fails(
        "extract_response_variables",
        json!({"execution_id": id, "mappings": {"x": "body.x"}}),
        "",
    );
    let details = c.ok("get_execution_details", json!({"execution_id": id}));
    assert_eq!(details["body_truncated"], true);
    assert_eq!(text(&details["response_body"]).len(), 1024 * 1024);
    assert!(text(&shop.get("/bin")["response_body"]).starts_with("<binary body: 3 bytes"));
    let down = c.ok("execute_request", json!({"method": "GET", "url": NOWHERE}));
    assert_eq!(down["status_code"], Value::Null);
    assert!(text(&down["error"]).contains("ConnectError"));

    let mut requests = vec![json!({"method": "GET", "url": "/slow", "api_id": api}); 8];
    requests.push(json!({"method": "GET", "url": "/{{nope}}", "api_id": api}));
    requests.push(json!({"method": "GET", "url": NOWHERE}));
    let start = Instant::now();
    let batch = c.ok("execute_batch_requests", json!({"requests": requests}));
    assert!(
        start.elapsed() < Duration::from_secs(4),
        "not sent in parallel"
    );
    assert_eq!(
        each(&batch, "index"),
        (0..10).map(Value::from).collect::<Vec<_>>()
    );
    for item in &list(&batch)[..8] {
        assert_eq!(item["result"]["status_code"], 200);
    }
    assert!(batch[8]["error"].is_string() && batch[8]["result"].is_null());
    assert!(batch[9]["result"]["error"].is_string());
    c.fails(
        "execute_batch_requests",
        json!({"requests": []}),
        "requests",
    );
}
