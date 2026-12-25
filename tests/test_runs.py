import asyncio, json, pathlib, sqlite3, threading, time, uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from fastmcp import Client
from support import data_dir, server

ROOT = data_dir()
ref = lambda n: {"$ref": f"#/components/schemas/{n}"}
body = lambda s: {"required": True, "content": {"application/json": {"schema": s}}}
resp = lambda s: {"description": "ok", "content": {"application/json": {"schema": s}}}
SPEC = {"openapi": "3.0.3", "info": {"title": "Shop", "version": "1"},
 "security": [{"bearer": []}],
 "components": {"securitySchemes": {"bearer": {"type": "http", "scheme": "bearer"}},
  "schemas": {
   "Creds": {"type": "object", "required": ["email", "password"], "properties": {"email": {"type": "string"}, "password": {"type": "string"}}},
   "User": {"type": "object", "required": ["id"], "properties": {"id": {"type": "integer"}}},
   "NewOrder": {"type": "object", "required": ["userId", "qty"], "properties": {"userId": {"type": "integer"}, "qty": {"type": "integer", "minimum": 1, "maximum": 5}}},
   "Order": {"type": "object", "required": ["id"], "properties": {"id": {"type": "integer"}}}}},
 "paths": {
  "/users": {"post": {"security": [], "requestBody": body(ref("Creds")), "responses": {"201": resp(ref("User"))}}},
  "/auth/login": {"post": {"security": [], "requestBody": body(ref("Creds")), "responses": {"200": resp({"type": "object", "properties": {"access_token": {"type": "string"}}})}}},
  "/orders": {"post": {"requestBody": body(ref("NewOrder")), "responses": {"201": resp(ref("Order"))}}},
  "/orders/{id}": {"parameters": [{"name": "id", "in": "path", "required": True, "schema": {"type": "integer"}}],
      "get": {"responses": {"200": resp(ref("Order"))}}}}}

TOKEN = "tok-123456789"
state = {"bug": True}
class H(BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def reply(self, code, obj, extra=()):
        data = json.dumps(obj).encode()
        self.send_response(code); self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        for k, v in extra: self.send_header(k, v)
        self.end_headers(); self.wfile.write(data)
    def do_any(self):
        raw = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        p = self.path.split("?")[0]
        if p == "/openapi.json": return self.reply(200, SPEC)
        if p == "/slow": time.sleep(0.7); return self.reply(200, {})
        if p == "/users": return self.reply(201, {"id": 7})
        if p == "/auth/login": return self.reply(200, {"access_token": TOKEN}, [("Set-Cookie", "sid=cookie-abc123456")])
        if self.headers.get("Authorization") != f"Bearer {TOKEN}": return self.reply(401, {})
        if p == "/orders":
            try: b = json.loads(raw); qty, uid = b["qty"], b["userId"]
            except Exception: return self.reply(400, {})
            if type(uid) is not int or type(qty) is not int: return self.reply(422, {})
            if qty < 1 or (qty > 5 and not state["bug"]): return self.reply(422, {})
            return self.reply(201, {"id": 99})
        if p == "/orders/99": return self.reply(200, {"id": 99})
        self.reply(404, {})
    do_GET = do_POST = do_any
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
            print("  rejected:", r.content[0].text[:130].replace("\n", " | "))
        print(len(await c.list_tools()), "tools")
        api = (await ok("register_api", name="shop", base_url=BASE))["id"]
        await ok("discover_api", api_id=api)
        eps = {f"{e['method']} {e['path']}": e["endpoint_id"] for e in (await ok("list_endpoints", api_id=api))["endpoints"]}

        flow = (await ok("generate_workflow_tests", api_id=api, workflow_description="sign up, then log in, then create an order, then get the order"))["test_cases"][0]
        edges = (await ok("generate_edge_cases", endpoint_id=eps["POST /orders"]))["test_cases"]
        sec = (await ok("generate_security_tests", endpoint_id=eps["GET /orders/{id}"]))["test_cases"]
        nocred = sec[0]
        suite = await ok("save_test_suite", name="all", test_cases=[flow["draft_id"], nocred["draft_id"]] + [e["draft_id"] for e in edges])
        sid = suite["suite_id"]
        cases = {x["name"]: x["test_case_id"] for x in (await ok("list_test_suites", api_id=api))[0]["test_cases"]}
        flow_id = cases[flow["name"]]

        # missing variables: the run completes and says why
        r = await ok("run_test_scenario", scenario_id=flow_id)
        assert r["status"] == "completed" and r["failed"] == 1, r
        steps = r["test_cases"][0]["steps"]
        assert [s["status"] for s in steps] == ["failed", "skipped", "skipped", "skipped"] and "{{email}}" in steps[0]["error"], steps

        await ok("set_request_variables", api_id=api, variables={"email": "a@b.test", "password": "password-123"})
        r = await ok("run_test_scenario", scenario_id=flow_id)
        assert r["passed"] == 1 and r["test_cases"][0]["steps"] == [], r
        # run-time values do not leak into the environment
        env = await ok("get_api_details", api_id=api)
        assert [v["key"] for v in env["environments"][0]["variables"]] == ["email", "password"]

        await ok("configure_auth", api_id=api, auth_type="bearer", credentials={"token": TOKEN})
        r = await ok("run_test_suite", suite_id=sid)
        print("  suite:", r["status"], r["total"], r["passed"], r["failed"], r["not_run"])
        failures = {x["name"]: x for x in r["test_cases"] if x["status"] == "failed"}
        for n, f in failures.items():
            s = f["steps"][0]; print("    FAIL", n, "->", s["status_code"], s["error"], [(a["field"], a["expected"], a["actual"]) for a in s["failed_assertions"]])
        assert r["status"] == "completed" and r["total"] == len(edges) + 2 and r["not_run"] == 0
        assert any("above maximum" in n for n in failures), failures.keys()
        assert r["test_cases"][0]["status"] == "failed"

        again = await ok("get_test_results", execution_id=r["execution_id"])
        assert again["failed"] == r["failed"]
        state["bug"] = False
        rr = await ok("rerun_failed_tests", execution_id=r["execution_id"])
        print("  rerun:", rr["total"], rr["passed"], rr["failed"])
        assert rr["execution_id"] != r["execution_id"] and rr["total"] == r["failed"] and rr["passed"] >= 1

        await ok("set_request_variables", api_id=api, variables={"id": "99"}, secret=False)
        single = await ok("run_test_case", test_case_id=cases[nocred["name"]])
        assert single["passed"] == 1 and single["total"] == 1, single
        await bad("rerun_failed_tests", execution_id=single["execution_id"])
        await bad("run_test_suite", suite_id=str(uuid.uuid4()))
        await bad("run_test_case", test_case_id=str(uuid.uuid4()))
        await bad("run_test_suite", suite_id=sid, environment_id=str(uuid.uuid4()))
        await bad("get_test_results", execution_id=str(uuid.uuid4()))
        await bad("stop_test_execution", execution_id=str(uuid.uuid4()))

        # chosen environment + assertion operators, timeouts, no-assertion rule
        other = await ok("register_environment", api_id=api, name="down", base_url="http://127.0.0.1:1")
        d = await ok("run_test_case", test_case_id=cases[nocred["name"]]) 
        dn = await ok("run_test_suite", suite_id=sid, environment_id=other["id"])
        assert dn["environment"] == "down" and dn["failed"] == dn["total"]
        errors = [x["steps"][0]["error"] for x in dn["test_cases"]]
        assert any("ConnectError" in e for e in errors) and any("Unknown variable" in e for e in errors), errors

        step = lambda url, asserts=[], **kw: {"name": url, "request": {"method": "GET", "url": url}, "assertions": [{"field": f, "operator": o, "expected": e} for f, o, e in asserts], **kw}
        case = lambda name, *steps: {"api_id": api, "name": name, "test_type": "happy_path", "steps": list(steps)}
        good = case("ops", step("/orders/99", [("status","equals",200), ("status","in",[200,201]), ("status","not_in",[500]), ("status","less_than",300),
            ("headers.Content-Type","contains","json"), ("body","type","object"), ('body["id"]',"type","integer"), ("body.id","equals",99),
            ("body.nope","exists",False), ("body.nope","not_equals","x"), ("body","contains","id")]))
        wrong = case("wrong", step("/orders/99", [("body.id","equals","99"), ("body.nope","exists",None), ("body.id","contains",9), ("junk","equals",1)]))
        implicit = case("implicit", step("/missing"))
        slow = case("timeout", step("/slow", timeout_ms=100))
        s2 = await ok("save_test_suite", name="ops", test_cases=[good, wrong, implicit, slow])
        r = await ok("run_test_suite", suite_id=s2["suite_id"])
        by = {x["name"]: x for x in r["test_cases"]}
        assert by["ops"]["status"] == "passed", by["ops"]
        assert len(by["wrong"]["steps"][0]["failed_assertions"]) == 4, by["wrong"]
        assert "404" in by["implicit"]["steps"][0]["error"] and "Timeout" in by["timeout"]["steps"][0]["error"], by

        # stop a long run
        s3 = await ok("save_test_suite", name="slow", test_cases=[case(f"s{i}", step("/slow")) for i in range(10)])
        start = time.time()
        r = await ok("run_test_suite", suite_id=s3["suite_id"], wait_seconds=0.2)
        assert r["status"] in ("running", "pending") and time.time() - start < 2, r
        await bad("rerun_failed_tests", execution_id=r["execution_id"])
        x = await ok("stop_test_execution", execution_id=r["execution_id"])
        print("  stopped:", x["status"], x["total"], x["passed"], x["not_run"])
        assert x["status"] == "cancelled" and x["not_run"] >= 7
        await asyncio.sleep(2)
        later = await ok("get_test_results", execution_id=r["execution_id"])
        assert later["status"] == "cancelled" and later["passed"] == x["passed"]
        assert (await ok("stop_test_execution", execution_id=r["execution_id"]))["status"] == "cancelled"
        full = await ok("run_test_suite", suite_id=s3["suite_id"])
        assert full["status"] == "completed" and full["passed"] == 10
        assert (await ok("stop_test_execution", execution_id=full["execution_id"]))["status"] == "completed"

        db = sqlite3.connect(f"{ROOT}/app.db")
        dump = "\n".join(db.iterdump())
        for secret in (TOKEN, "password-123", "cookie-abc123456"):
            rows = [l[:200] for l in dump.splitlines() if secret in l and ('"step_results"' in l or '"assertion_results"' in l)]
            assert not rows, (secret, rows[:2])
        await ok("unregister_api", api_id=api)
        assert [db.execute(f"select count(*) from {t}").fetchone()[0] for t in ("test_executions", "step_results", "assertion_results")] == [0, 0, 0]
    log = pathlib.Path(ROOT, "server.log").read_text()
    assert "Traceback" not in log and "broke off" not in log, log[-3000:]
    print("ALL PASSED")

def test_runs():
    asyncio.run(main())
