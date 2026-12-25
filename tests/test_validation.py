import asyncio, json, pathlib, threading, uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from fastmcp import Client
from support import data_dir, server

ROOT = data_dir()
ref = lambda n: {"$ref": f"#/components/schemas/{n}"}
resp = lambda s, m="application/json": {"description": "ok", "content": {m: {"schema": s}}}
USER = {"type": "object", "required": ["id", "name", "pw"], "properties": {
    "id": {"type": "integer"}, "name": {"type": "string"}, "pw": {"type": "string", "writeOnly": True},
    "nick": {"type": "string", "nullable": True}, "score": {"type": "number", "minimum": 0, "exclusiveMinimum": True},
    "boss": {"allOf": [ref("User")], "nullable": True}, "mail": {"type": "string", "format": "email"}}}
SPEC30 = {"openapi": "3.0.3", "info": {"title": "t", "version": "1"}, "servers": [{"url": "/api"}],
    "components": {"schemas": {"User": USER}},
    "paths": {
        "/users/{id}": {"get": {"responses": {"200": resp(ref("User")), "4XX": resp({"type": "object"})}}},
        "/users/me": {"get": {"responses": {"200": resp({"type": "array"})}}},
        "/text": {"get": {"responses": {"200": resp({"type": "string"}, "text/plain")}}},
        "/empty": {"delete": {"responses": {"204": {"description": "x"}}}},
        "/maybe": {"get": {"responses": {"200": resp({"type": "object", "nullable": True, "required": ["a"]})}}}}}
SPEC31 = {"openapi": "3.1.0", "info": {"title": "t", "version": "2"},
    "components": {"schemas": {"N": {"type": ["string", "null"]}}},
    "paths": {"/api/maybe": {"get": {"responses": {"default": resp({"type": "object", "properties": {"a": ref("N")}})}}}}}
SWAG = {"swagger": "2.0", "info": {"title": "t", "version": "3"}, "basePath": "/api",
    "definitions": {"U": {"type": "object", "required": ["id"], "properties": {"id": {"type": "string"}}}},
    "paths": {"/users/{id}": {"get": {"produces": ["application/json"],
        "responses": {"200": {"description": "ok", "schema": {"$ref": "#/definitions/U"}}}}}}}

good = {"id": 1, "name": "a", "nick": None, "score": 1, "boss": None, "mail": "a@b.co"}
bad_user = {"id": "1", "nick": 5, "score": 0, "boss": {"id": 2}, "mail": "nope"}
ROUTES = {"/api/users/1": (200, good), "/api/users/2": (200, bad_user), "/api/users/me": (200, []),
          "/api/users/404": (404, {}), "/api/users/500": (500, {}), "/api/text": (200, "hi"),
          "/api/empty": (204, None), "/api/maybe": (200, None), "/api/nope": (200, {})}
spec = {"v": SPEC30}
hits = []


class H(BaseHTTPRequestHandler):
    def log_message(self, *a): pass

    def do_any(self):
        hits.append(self.path)
        p = self.path.split("?")[0]
        code, obj = (200, spec["v"]) if p == "/openapi.json" else ROUTES.get(p, (200, {}))
        if p == "/api/login":
            obj = {"token": "tok-SECRET-123456", "n": len(hits), "items": [{"id": len(hits), "k": "v"}]}
        ctype = "text/plain" if p == "/api/text" else "application/json"
        data = b"" if code == 204 else (obj.encode() if ctype == "text/plain" else json.dumps(obj).encode())
        self.send_response(code)
        if data:
            self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(data)))
        self.send_header("X-Request-Id", str(len(hits)))
        self.end_headers()
        self.wfile.write(data)

    do_GET = do_DELETE = do_any


srv = ThreadingHTTPServer(("127.0.0.1", 0), H)
threading.Thread(target=srv.serve_forever, daemon=True).start()
BASE = f"http://127.0.0.1:{srv.server_port}"


def a(f, o, e=None):
    return {"field": f, "operator": o, "expected": e}


async def main():
    t = server(ROOT)
    async with Client(t) as c:
        async def ok(tool, **kw):
            r = await c.call_tool(tool, kw, raise_on_error=False)
            assert not r.is_error, (tool, r.content[0].text)
            d = r.structured_content
            return d["result"] if list(d) == ["result"] else d

        async def bad(tool, **kw):
            r = await c.call_tool(tool, kw, raise_on_error=False)
            assert r.is_error, (tool, kw)
            print("  rejected:", r.content[0].text[:140].replace("\n", " | "))

        print(len(await c.list_tools()), "tools")
        api = (await ok("register_api", name="shop", base_url=BASE))["id"]

        async def get(url, method="GET"):
            return (await ok("execute_request", method=method, url=url, api_id=api))["execution_id"]

        e1 = await get("/api/users/1")
        await bad("validate_api_contract", api_id=api, execution_id=e1)
        await ok("discover_api", api_id=api)

        async def contract(url, method="GET"):
            return await ok("validate_api_contract", api_id=api, execution_id=await get(url, method))

        r = await contract("/api/users/1")
        assert r["valid"] and r["endpoint"] == "GET /users/{id}", r
        r = await contract("/api/users/2")
        assert not r["valid"]
        for v in r["violations"]:
            print("   ", v["location"], v["rule"], v["message"][:70])
        where = {v["location"] for v in r["violations"]}
        assert {"body", "body.id", "body.nick", "body.score", "body.boss", "body.mail"} <= where, where
        assert not any("'pw'" in v["message"] for v in r["violations"])
        r = await contract("/api/users/me")
        assert r["valid"] and r["endpoint"] == "GET /users/me", r
        assert (await contract("/api/users/404"))["valid"]
        r = await contract("/api/users/500")
        assert r["violations"][0]["rule"] == "status", r
        r = await contract("/api/text")
        assert r["valid"] and r["warnings"], r
        r = await contract("/api/empty", "DELETE")
        assert r["valid"] and not r["warnings"], r
        assert (await contract("/api/maybe"))["valid"]
        r = await contract("/api/nope")
        assert not r["valid"] and r["endpoint"] is None and r["violations"][0]["rule"] == "endpoint", r
        ROUTES["/api/maybe"] = (200, {})
        r = await contract("/api/maybe")
        assert not r["valid"] and "'a'" in r["violations"][0]["message"], r

        spec["v"] = SPEC31
        await ok("refresh_api_schema", api_id=api)
        ROUTES["/api/maybe"] = (200, {"a": None})
        assert (await contract("/api/maybe"))["valid"]
        ROUTES["/api/maybe"] = (200, {"a": 1})
        r = await contract("/api/maybe")
        assert r["violations"][0]["location"] == "body.a", r
        spec["v"] = SWAG
        await ok("refresh_api_schema", api_id=api)
        r = await contract("/api/users/1")
        assert r["violations"][0]["location"] == "body.id", r

        other = (await ok("register_api", name="other", base_url=BASE))["id"]
        await bad("validate_api_contract", api_id=other, execution_id=e1)

        schema = {"type": "object", "required": ["id"],
                  "properties": {"id": {"type": "integer"}, "name": {"$ref": "#/$defs/s"}},
                  "$defs": {"s": {"type": "string", "maxLength": 0}}}
        r = await ok("validate_response_schema", execution_id=e1, schema=schema)
        assert not r["valid"] and r["errors"][0]["location"] == "body.name" and r["errors"][0]["rule"] == "maxLength", r
        assert (await ok("validate_response_schema", execution_id=e1, schema={"type": "object"}))["valid"]
        before = len(hits)
        await bad("validate_response_schema", execution_id=e1, schema={"$ref": f"{BASE}/remote.json"})
        assert len(hits) == before, "remote ref was fetched"
        await bad("validate_response_schema", execution_id=e1, schema={"type": "nonsense"})
        await bad("validate_response_schema", execution_id=str(uuid.uuid4()), schema={})
        r = await ok("validate_response_schema", execution_id=await get("/api/text"), schema={"type": "string"})
        assert not r["valid"] and r["errors"][0]["rule"] == "json"

        r = await ok("assert_response", execution_id=e1, assertions=[
            a("status", "equals", 200), a("body.name", "equals", "a"), a("duration_ms", "less_than", 5000),
            a("headers.Content-Type", "contains", "json"), a("body.zzz", "exists"), a("body.id", "in", 5)])
        assert r["failed"] == 2 and not r["passed"] and "missing" in r["results"][4]["message"], r
        await bad("assert_response", execution_id=e1, assertions=[])
        down = (await ok("execute_request", method="GET", url="http://127.0.0.1:1/"))["execution_id"]
        await bad("assert_response", execution_id=down, assertions=[a("status", "equals", 200)])

        l1, l2 = await get("/api/login"), await get("/api/login")
        r = await ok("compare_responses", execution_id_1=l1, execution_id_2=l2)
        paths = {d["path"] for d in r["body_differences"]}
        assert not r["identical"] and paths == {"body.n", "body.items[0].id"} and r["header_differences"] == [], r
        assert (await ok("compare_responses", execution_id_1=l1, execution_id_2=l2, ignore=["body.n", "body.items[*].id"]))["identical"]
        assert (await ok("compare_responses", execution_id_1=l1, execution_id_2=l2, ignore=["body"]))["identical"]
        r = await ok("compare_responses", execution_id_1=l1, execution_id_2=e1)
        changes = {d["path"]: d["change"] for d in r["body_differences"]}
        assert changes["body.token"] == "removed" and changes["body.id"] == "added", changes
        await ok("extract_response_variables", execution_id=l1, mappings={"token": "body.token"})
        for tool, kw in [("compare_responses", dict(execution_id_1=l1, execution_id_2=e1)),
                         ("assert_response", dict(execution_id=l1, assertions=[a("body.token", "equals", "x")])),
                         ("validate_response_schema", dict(execution_id=l1, schema={"properties": {"token": {"type": "integer"}}}))]:
            assert "tok-SECRET" not in json.dumps(await ok(tool, **kw)), tool

        suite = await ok("save_test_suite", name="s", test_cases=[{"api_id": api, "name": "c", "test_type": "happy_path",
            "steps": [{"name": "s", "request": {"method": "GET", "url": "/api/users/1"},
                       "assertions": [a("duration_ms", "less_than", 5000)]}]}])
        run = await ok("run_test_suite", suite_id=suite["suite_id"])
        assert run["passed"] == 1, run
        await bad("assert_response", execution_id=run["execution_id"], assertions=[a("status", "equals", 200)])
    assert "Traceback" not in pathlib.Path(ROOT, "server.log").read_text()
    print("ALL PASSED")



def test_validation():
    asyncio.run(main())
