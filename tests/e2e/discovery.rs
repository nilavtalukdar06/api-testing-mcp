use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::mock::{Mock, Response};
use crate::support::{Client, DataDir, NOWHERE, count};

const LEGACY: &str = "
swagger: '2.0'
info: {title: Legacy, version: 2020-01-01}
basePath: /v1
consumes: [application/json]
securityDefinitions: {key: {type: apiKey, in: header, name: X-Key}}
definitions:
  Pet: {type: object, properties: {born: {type: string, example: 2020-01-01}}}
paths:
  /pets:
    post:
      parameters:
        - {in: body, name: pet, required: true, schema: {$ref: '#/definitions/Pet'}}
        - {in: query, name: dry, type: boolean}
      responses:
        200: {description: ok, schema: {$ref: '#/definitions/Pet'}}
  /upload:
    post:
      consumes: [multipart/form-data]
      parameters: [{in: formData, name: f, type: file, required: true}]
      responses: {default: {description: x}}
";

fn spec() -> Value {
    let user = json!({"$ref": "#/components/schemas/User"});
    let user_body = json!({"application/json": {"schema": user}});
    json!({
        "openapi": "3.1.0",
        "info": {"title": "Shop", "version": "1"},
        "security": [{"bearer": []}],
        "components": {
            "securitySchemes": {"bearer": {"type": "http", "scheme": "bearer"}, "unused": {"type": "apiKey"}},
            "parameters": {"Id": {"name": "id", "in": "path", "required": true, "schema": {"type": "integer"}}},
            "schemas": {"User": {"type": "object", "properties": {"name": {"type": "string"}, "friend": user}}}
        },
        "paths": {
            "/users/{id}": {
                "parameters": [{"$ref": "#/components/parameters/Id"}],
                "get": {"tags": ["users"], "summary": "Get a user", "operationId": "getUser",
                        "responses": {"200": {"description": "ok", "content": user_body}}},
                "delete": {"tags": ["admin"], "security": [], "responses": {"204": {"description": "gone"}}}
            },
            "/users": {"post": {"tags": ["users"], "requestBody": {"required": true, "content": user_body},
                                "responses": {"201": {"description": "made"}}}}
        }
    })
}

#[test]
fn specs_are_found_read_and_refreshed() {
    let files = Arc::new(Mutex::new(HashMap::from([
        ("/openapi.json", ("application/json", spec().to_string())),
        ("/legacy.yaml", ("application/yaml", LEGACY.to_string())),
        (
            "/page.html",
            ("text/html", "<html><body>hi</body></html>".to_string()),
        ),
    ])));
    let served = files.clone();
    let mock = Mock::start(
        move |request| match served.lock().unwrap().get(&*request.path) {
            Some((content_type, body)) => Response::new(200, content_type, body.clone()),
            None => Response::json(404, json!({})),
        },
    );
    let publish = |spec: &Value| {
        let file = ("application/json", spec.to_string());
        files.lock().unwrap().insert("/openapi.json", file);
    };
    let spec_url = format!("{}/openapi.json", mock.url);

    let root = DataDir::new();
    let c = Client::start(&root);
    let api = c.register("shop", &format!("{}/api/v1", mock.url));
    let this = json!({"api_id": api});
    c.fails("list_endpoints", this.clone(), "discover_api");
    c.fails("refresh_api_schema", this.clone(), "discover_api");

    let first = c.ok("discover_api", this.clone());
    assert_eq!(first["spec_url"], spec_url);
    assert_eq!(first["endpoint_count"], 3);
    assert_eq!(
        (&first["changed"], &first["changes"]),
        (&json!(true), &Value::Null)
    );
    assert_eq!(c.ok("get_api_details", this.clone())["spec_url"], spec_url);
    let again = c.ok("refresh_api_schema", this.clone());
    assert_eq!(again["changed"], false);
    assert_eq!(again["spec_id"], first["spec_id"]);

    let total = |filters: Value| {
        c.ok("list_endpoints", json!({"api_id": api, "filters": filters}))["total"].take()
    };
    assert_eq!(total(json!({})), 3);
    assert_eq!(total(json!({"method": "get"})), 1);
    assert_eq!(total(json!({"tag": "USERS"})), 2);
    assert_eq!(total(json!({"search": "getuser"})), 1);
    assert_eq!(total(json!({"limit": 1, "offset": 2})), 3);
    c.fails(
        "list_endpoints",
        json!({"api_id": api, "filters": {"methd": "get"}}),
        "methd",
    );

    let at = |method: &str, path: &str| json!({"api_id": api, "method": method, "path": path});
    let get = c.ok("inspect_endpoint", at("get", "users/{id}/"));
    let id = json!({"name": "id", "location": "path", "required": true, "description": null, "type": "integer"});
    assert_eq!(get["parameters"], json!([id]));
    assert_eq!(
        get["security_schemes"]
            .as_object()
            .unwrap()
            .keys()
            .collect::<Vec<_>>(),
        ["bearer"]
    );
    assert_eq!(get["security"], json!([{"bearer": []}]));
    assert_eq!(
        c.ok("inspect_endpoint", at("DELETE", "/users/{id}"))["security"],
        json!([])
    );
    let schema = c.ok("get_api_schema", at("GET", "/users/{id}"));
    let user = &schema["responses"]["200"]["content"]["application/json"];
    assert_eq!(
        user["properties"]["friend"],
        json!({"$ref": "#/components/schemas/User"})
    );
    assert_eq!(schema["truncated"], false);
    c.fails("inspect_endpoint", at("GET", "/user/{id}"), "/user/{id}");

    let mut changed = spec();
    changed["components"]["schemas"]["User"]["properties"]["age"] = json!({"type": "integer"});
    changed["paths"]["/users/{id}"]
        .as_object_mut()
        .unwrap()
        .remove("delete");
    changed["paths"]["/health"] = json!({"get": {"responses": {"200": {"description": "ok"}}}});
    publish(&changed);
    assert_eq!(
        c.ok("refresh_api_schema", this.clone())["changes"],
        json!({"added": ["GET /health"], "removed": ["DELETE /users/{id}"],
               "modified": ["POST /users", "GET /users/{id}"]})
    );
    assert_eq!(total(json!({})), 3);
    publish(&spec());
    c.ok("refresh_api_schema", this.clone());
    assert_eq!(total(json!({"search": "health"})), 0);

    let from = |url: &str| json!({"api_id": api, "spec_url": url});
    c.fails("discover_api", from(&format!("{}/page.html", mock.url)), "");
    c.fails(
        "discover_api",
        from(&format!("{}/missing.json", mock.url)),
        "404",
    );
    c.fails("discover_api", from(&format!("{NOWHERE}/openapi.json")), "");
    c.fails("discover_api", from("file:///etc/passwd"), "http");
    assert_eq!(c.ok("get_api_details", this.clone())["spec_url"], spec_url);

    let legacy = c.ok("discover_api", from(&format!("{}/legacy.yaml", mock.url)));
    assert_eq!(legacy["spec_format"], "swagger 2.0");
    assert_eq!(legacy["version"], "2020-01-01");
    assert_eq!(legacy["endpoint_count"], 2);
    let pets = c.ok("get_api_schema", at("post", "/pets"));
    let pet = &pets["request_body"]["content"]["application/json"];
    assert_eq!(pet["properties"]["born"]["example"], "2020-01-01");
    assert_eq!(pets["parameters"][0]["schema"], json!({"type": "boolean"}));
    assert!(pets["responses"]["200"].is_object());
    let upload = c.ok("inspect_endpoint", at("post", "/upload"));
    assert_eq!(
        upload["request_content_types"],
        json!(["multipart/form-data"])
    );
    assert_eq!(upload["request_body_required"], true);

    c.ok("unregister_api", this);
    let db = root.database();
    assert_eq!((count(&db, "api_specs"), count(&db, "endpoints")), (0, 0));
}
