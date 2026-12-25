import asyncio, json, pathlib, sqlite3, threading, uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from fastmcp import Client
from support import data_dir, server

ROOT = data_dir()
ref = lambda n: {"$ref": f"#/components/schemas/{n}"}
body = lambda s: {"required": True, "content": {"application/json": {"schema": s}}}
resp = lambda s: {"description": "ok", "content": {"application/json": {"schema": s}}}
SPEC = {"openapi": "3.0.3", "info": {"title": "Shop", "version": "1"}, "servers": [{"url": "/api"}],
 "security": [{"bearer": []}],
 "components": {"securitySchemes": {"bearer": {"type": "http", "scheme": "bearer"}},
  "schemas": {
   "Creds": {"type": "object", "required": ["email", "password"], "properties": {"email": {"type": "string", "format": "email"}, "password": {"type": "string", "minLength": 8, "maxLength": 20}}},
   "User": {"type": "object", "required": ["id"], "properties": {"id": {"type": "integer"}, "email": {"type": "string"}, "boss": ref("User")}},
   "NewOrder": {"type": "object", "required": ["userId", "qty"], "additionalProperties": False, "properties": {
       "userId": {"type": "integer"}, "qty": {"type": "integer", "minimum": 1, "maximum": 5}, "note": {"type": "string", "nullable": True}, "kind": {"enum": ["a", "b"]},
       "tags": {"type": "array", "minItems": 1, "items": {"type": "string"}}}},
   "Order": {"type": "object", "required": ["id"], "properties": {"id": {"type": "integer"}}}}},
 "paths": {
  "/users": {"post": {"security": [], "requestBody": body(ref("Creds")), "responses": {"201": resp(ref("User"))}},
             "get": {"responses": {"200": resp({"type": "array", "items": ref("User")})}}},
  "/auth/login": {"post": {"security": [], "requestBody": body(ref("Creds")), "responses": {"200": resp({"type": "object", "properties": {"data": {"type": "object", "properties": {"access_token": {"type": "string"}}}}})}}},
  "/orders": {"post": {"summary": "Create an order", "requestBody": body(ref("NewOrder")), "responses": {"201": resp(ref("Order")), "409": {"description": "dup"}, "422": {"description": "bad"}}}},
  "/orders/{id}": {"parameters": [{"name": "id", "in": "path", "required": True, "schema": {"type": "integer"}}],
      "get": {"parameters": [{"name": "expand", "in": "query", "required": True, "schema": {"type": "boolean"}}], "responses": {"200": resp(ref("Order"))}},
      "delete": {"responses": {"204": {"description": "x"}}}}}}

class H(BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def reply(self, code, obj):
        data = json.dumps(obj).encode()
        self.send_response(code); self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data))); self.end_headers(); self.wfile.write(data)
    def do_any(self):
        raw = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        p = self.path.split("?")[0]
        if p == "/openapi.json": return self.reply(200, SPEC)
        if (self.command, p) == ("POST", "/api/users"): return self.reply(201, {"id": 7})
        if p == "/api/auth/login": return self.reply(200, {"data": {"access_token": "tok-123456789"}})
        if self.headers.get("Authorization") != "Bearer tok-123456789": return self.reply(401, {})
        if (self.command, p) == ("POST", "/api/orders"): return self.reply(201 if type(json.loads(raw)["userId"]) is int else 422, {"id": 99})
        self.reply(200, {"id": 99})
    do_GET = do_POST = do_DELETE = do_any
srv = ThreadingHTTPServer(("127.0.0.1", 0), H)
threading.Thread(target=srv.serve_forever, daemon=True).start()
BASE = f"http://127.0.0.1:{srv.server_port}"

async def main():
    t = server(ROOT)
    async with Client(t) as c:
        async def ok(tool, **a):
            r = await c.call_tool(tool, a, raise_on_error=False)
            assert not r.is_error, (tool, r.content[0].text)
            d = r.structured_content
            return d["result"] if list(d) == ["result"] else d
        async def bad(tool, **a):
            r = await c.call_tool(tool, a, raise_on_error=False)
            assert r.is_error, (tool, a)
            print("  rejected:", r.content[0].text.replace(BASE, "")[:150].replace("\n", " | "))
        print(len(await c.list_tools()), "tools")
        api = (await ok("register_api", name="shop", base_url=BASE))["id"]
        await bad("generate_test_cases", api_id=api, endpoints=["GET /users"], test_types=["happy_path"])
        await ok("discover_api", api_id=api)
        eps = {f"{e['method']} {e['path']}": e["endpoint_id"] for e in (await ok("list_endpoints", api_id=api))["endpoints"]}
        assert (await ok("inspect_endpoint", api_id=api, method="post", path="/orders"))["endpoint_id"] == eps["POST /orders"]

        g = await ok("generate_test_cases", api_id=api, endpoints=["post /orders", eps["GET /orders/{id}"]], test_types=["happy_path"])
        happy = g["test_cases"]
        req = happy[0]["steps"][0]["request"]
        assert req["url"] == "/api/orders" and req["body"] == {"userId": 1, "qty": 1}, req
        assert happy[1]["steps"][0]["request"]["url"] == "/api/orders/{{id}}" and happy[1]["requires_variables"] == ["id"]
        assert happy[1]["steps"][0]["request"]["params"] == {"expand": True}

        e = await ok("generate_edge_cases", endpoint_id=eps["POST /orders"])
        titles = [x["name"].split(": ", 1)[1] for x in e["test_cases"]]
        print("  edge:", titles)
        for want in ("missing body field qty", "body qty: below minimum", "body qty: above maximum", "body qty: at maximum", "body kind: value outside the enum", "body tags: fewer than minItems", "unexpected body field", "malformed JSON body", "body userId: null"):
            assert want in titles, want
        by = {x["name"].split(": ", 1)[1]: x for x in e["test_cases"]}
        assert by["body qty: below minimum"]["steps"][0]["request"]["body"] == {"userId": 1, "qty": 0}
        assert by["missing body field qty"]["steps"][0]["assertions"][0] == {"field": "status", "operator": "in", "expected": [400, 422]}
        e2 = await ok("generate_edge_cases", endpoint_id=eps["GET /orders/{id}"])
        print("  edge:", [(x["name"].split(": ",1)[1], x["steps"][0]["request"]["url"]) for x in e2["test_cases"]])

        s = await ok("generate_security_tests", endpoint_id=eps["GET /orders/{id}"])
        print("  security:", [x["name"].split(": ", 1)[1] for x in s["test_cases"]])
        assert len(s["test_cases"]) == 6
        none = await ok("generate_security_tests", endpoint_id=eps["POST /users"])
        assert none["test_cases"] == [] and none["notes"]

        many = await ok("generate_test_cases", api_id=api, endpoints=list(eps.values()), test_types=["happy_path", "edge_case", "security"])
        assert len(many["test_cases"]) == 60 and any("Returned 60 of" in n for n in many["notes"])
        await bad("generate_test_cases", api_id=api, endpoints=["GET /nope"], test_types=["happy_path"])
        await bad("generate_edge_cases", endpoint_id=str(uuid.uuid4()))

        desc = "Sign up a user, then the user logs in, create an order and get the order, finally delete the order"
        w = await ok("generate_workflow_tests", api_id=api, workflow_description=desc)
        case = w["test_cases"][0]; steps = case["steps"]
        for st in steps: print("  step:", st["name"], "|", st["request"]["method"], st["request"]["url"], st["request"]["body"], st["extract"], st["request"]["headers"])
        assert [(x["request"]["method"], x["request"]["url"]) for x in steps] == [("POST", "/api/users"), ("POST", "/api/auth/login"), ("POST", "/api/orders"), ("GET", "/api/orders/{{order_id}}"), ("DELETE", "/api/orders/{{order_id}}")], w
        assert case["requires_variables"] == ["email", "password"], case["requires_variables"]
        assert steps[2]["request"]["body"]["userId"] == "{{userId|json}}" and "userId" in steps[0]["extract"]
        x = await ok("generate_workflow_tests", api_id=api, workflow_description="1. POST /orders\n2. GET /orders/{id}")
        assert x["test_cases"][0]["steps"][0]["extract"] == {"order_id": "body.id"}
        await bad("generate_workflow_tests", api_id=api, workflow_description="launch the rocket")

        # the generated request/extract format runs on the execution engine
        await ok("set_request_variables", api_id=api, variables={"email": "a@b.test", "password": "password-123"})
        for st in steps:
            r = await ok("execute_request", api_id=api, **st["request"])
            assert r["status_code"] in (200, 201), (st["name"], r)
            if st["extract"]:
                await ok("extract_response_variables", execution_id=r["execution_id"], mappings=st["extract"])

        edited = dict(happy[0], name="edited by hand")
        manual = {"api_id": api, "name": "manual", "test_type": "edge_case", "steps": [{"name": "s", "request": {"method": "GET", "url": "/api/users"}}]}
        suite = await ok("save_test_suite", name="smoke", test_cases=[happy[1]["draft_id"], case["draft_id"], edited, manual])
        assert suite["test_case_count"] == 4 and suite["step_count"] == 8 and suite["test_types"] == {"happy_path": 3, "edge_case": 1}, suite
        assert [s["name"] for s in await ok("list_test_suites", api_id=api)] == ["smoke"]
        await bad("save_test_suite", name="smoke", test_cases=[manual])
        await bad("save_test_suite", name="x", test_cases=["draft-nope"])
        await bad("save_test_suite", name="x", test_cases=[])
        other = (await ok("register_api", name="other", base_url=BASE))["id"]
        await bad("save_test_suite", name="x", test_cases=[manual, dict(manual, api_id=other)])
        await bad("save_test_suite", name="x", test_cases=[dict(happy[0], api_id=other)])
        assert await ok("list_test_suites", api_id=other) == []

        db = sqlite3.connect(f"{ROOT}/app.db")
        n = lambda t: db.execute(f"select count(*) from {t}").fetchone()[0]
        assert (n("test_suites"), n("test_cases"), n("test_steps")) == (1, 4, 8) and n("assertions") > 8
        await ok("unregister_api", api_id=api)
        assert [n(t) for t in ("test_suites", "test_cases", "test_steps", "assertions", "endpoints")] == [0] * 5
    assert "Traceback" not in pathlib.Path(ROOT, "server.log").read_text()
    print("ALL PASSED")

def test_generation():
    asyncio.run(main())
