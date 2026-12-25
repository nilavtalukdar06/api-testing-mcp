import asyncio, copy, functools, json, pathlib, threading
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from fastmcp import Client
from support import data_dir, server

ROOT = data_dir(); WWW = pathlib.Path(ROOT, "www"); WWW.mkdir()
class H(SimpleHTTPRequestHandler):
    def log_message(self, *a): pass
srv = ThreadingHTTPServer(("127.0.0.1", 0), functools.partial(H, directory=str(WWW)))
threading.Thread(target=srv.serve_forever, daemon=True).start()
BASE = f"http://127.0.0.1:{srv.server_port}"

ref = lambda n: {"$ref": f"#/components/schemas/{n}"}
spec = {"openapi": "3.1.0", "info": {"title": "Shop", "version": "1"},
 "security": [{"bearer": []}],
 "components": {
  "securitySchemes": {"bearer": {"type": "http", "scheme": "bearer"}, "unused": {"type": "apiKey"}},
  "parameters": {"Id": {"name": "id", "in": "path", "required": True, "schema": {"type": "integer"}}},
  "schemas": {"User": {"type": "object", "properties": {"name": {"type": "string"}, "friend": ref("User")}}}},
 "paths": {
  "/users/{id}": {"parameters": [{"$ref": "#/components/parameters/Id"}],
    "get": {"tags": ["users"], "summary": "Get a user", "operationId": "getUser",
      "responses": {"200": {"description": "ok", "content": {"application/json": {"schema": ref("User")}}}}},
    "delete": {"tags": ["admin"], "security": [], "responses": {"204": {"description": "gone"}}}},
  "/users": {"post": {"tags": ["users"], "requestBody": {"required": True, "content": {"application/json": {"schema": ref("User")}}},
      "responses": {"201": {"description": "made"}}}}}}
swagger = """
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
"""
(WWW/"openapi.json").write_text(json.dumps(spec))
(WWW/"legacy.yaml").write_text(swagger)
(WWW/"page.html").write_text("<html><body>hi</body></html>")

async def main():
    t = server(ROOT)
    async with Client(t) as c:
        async def ok(tool, **a):
            r = await c.call_tool(tool, a, raise_on_error=False)
            assert not r.is_error, (tool, r.content[0].text)
            return r.structured_content
        async def bad(tool, **a):
            r = await c.call_tool(tool, a, raise_on_error=False)
            assert r.is_error, (tool, a)
            print("  rejected:", r.content[0].text.replace(BASE, "")[:120].replace("\n", " | "))
        print(len(await c.list_tools()), "tools")
        api = (await ok("register_api", name="shop", base_url=f"{BASE}/api/v1"))["id"]
        await bad("list_endpoints", api_id=api)
        await bad("refresh_api_schema", api_id=api)

        d = await ok("discover_api", api_id=api)   # probes; found at server root
        assert d["spec_url"] == f"{BASE}/openapi.json" and d["endpoint_count"] == 3 and d["changed"] and d["changes"] is None, d
        assert (await ok("get_api_details", api_id=api))["spec_url"] == d["spec_url"]
        again = await ok("refresh_api_schema", api_id=api)
        assert not again["changed"] and again["spec_id"] == d["spec_id"]

        assert (await ok("list_endpoints", api_id=api))["total"] == 3
        for f, n in [({"method": "get"}, 1), ({"tag": "USERS"}, 2), ({"search": "getuser"}, 1), ({"limit": 1, "offset": 2}, 3)]:
            r = await ok("list_endpoints", api_id=api, filters=f)
            assert r["total"] == n, (f, r)
        await bad("list_endpoints", api_id=api, filters={"methd": "get"})

        i = await ok("inspect_endpoint", api_id=api, method="get", path="users/{id}/")
        assert i["parameters"] == [{"name": "id", "location": "path", "required": True, "description": None, "type": "integer"}], i
        assert list(i["security_schemes"]) == ["bearer"] and i["security"] == [{"bearer": []}]
        assert (await ok("inspect_endpoint", api_id=api, method="DELETE", path="/users/{id}"))["security"] == []
        s = await ok("get_api_schema", api_id=api, method="GET", path="/users/{id}")
        user = s["responses"]["200"]["content"]["application/json"]
        assert user["properties"]["friend"] == ref("User") and not s["truncated"], s
        await bad("inspect_endpoint", api_id=api, method="GET", path="/user/{id}")

        # change only a referenced component, drop one endpoint, add one
        new = copy.deepcopy(spec)
        new["components"]["schemas"]["User"]["properties"]["age"] = {"type": "integer"}
        del new["paths"]["/users/{id}"]["delete"]
        new["paths"]["/health"] = {"get": {"responses": {"200": {"description": "ok"}}}}
        (WWW/"openapi.json").write_text(json.dumps(new))
        r = await ok("refresh_api_schema", api_id=api)
        assert r["changes"] == {"added": ["GET /health"], "removed": ["DELETE /users/{id}"], "modified": ["POST /users", "GET /users/{id}"]}, r
        assert (await ok("list_endpoints", api_id=api))["total"] == 3
        # reverting is picked up as the newest version
        (WWW/"openapi.json").write_text(json.dumps(spec))
        await ok("refresh_api_schema", api_id=api)
        assert (await ok("list_endpoints", api_id=api, filters={"search": "health"}))["total"] == 0

        await bad("discover_api", api_id=api, spec_url=f"{BASE}/page.html")
        await bad("discover_api", api_id=api, spec_url=f"{BASE}/missing.json")
        await bad("discover_api", api_id=api, spec_url="http://127.0.0.1:1/openapi.json")
        await bad("discover_api", api_id=api, spec_url="file:///etc/passwd")
        assert (await ok("get_api_details", api_id=api))["spec_url"] == f"{BASE}/openapi.json"

        d = await ok("discover_api", api_id=api, spec_url=f"{BASE}/legacy.yaml")
        assert d["spec_format"] == "swagger 2.0" and d["version"] == "2020-01-01" and d["endpoint_count"] == 2, d
        s = await ok("get_api_schema", api_id=api, method="post", path="/pets")
        assert s["request_body"]["content"]["application/json"]["properties"]["born"]["example"] == "2020-01-01"
        assert s["parameters"][0]["schema"] == {"type": "boolean"} and "200" in s["responses"]
        u = await ok("inspect_endpoint", api_id=api, method="post", path="/upload")
        assert u["request_content_types"] == ["multipart/form-data"] and u["request_body_required"]

        await ok("unregister_api", api_id=api)
    import sqlite3
    db = sqlite3.connect(f"{ROOT}/app.db")
    assert [db.execute(f"select count(*) from {x}").fetchone()[0] for x in ("api_specs", "endpoints")] == [0, 0]
    print("ALL PASSED")

def test_discovery():
    asyncio.run(main())
