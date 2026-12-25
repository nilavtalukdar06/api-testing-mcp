import asyncio, json, pathlib, shutil, sqlite3, subprocess, threading, uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlsplit
from xml.etree import ElementTree
from fastmcp import Client
from support import DATA, data_dir, server
from jsonschema import Draft7Validator

ROOT = data_dir()
NEWMAN = shutil.which("newman")
TOKEN = "tok-SECRET-123456"
PASSWORD = r'hunter2-"long"\secret & more'
log = []


class H(BaseHTTPRequestHandler):
    def log_message(self, *a): pass

    def reply(self, code, obj, extra=()):
        data = json.dumps(obj).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        for k, v in extra:
            self.send_header(k, v)
        self.end_headers()
        self.wfile.write(data)

    def do_any(self):
        u = urlsplit(self.path)
        raw = self.rfile.read(int(self.headers.get("Content-Length", 0))).decode()
        p = u.path
        try:
            body = json.loads(raw) if raw else None
        except ValueError:
            body = raw
        auth = self.headers.get("Authorization")
        log.append((self.command, p, parse_qs(u.query, keep_blank_values=True), body, auth, self.headers.get("X-Api-Key")))
        if p == "/login":
            return self.reply(200, {"data": {"access_token": TOKEN}, "id": 7}, [("Set-Cookie", "sid=cookie-abc123456"), ("X-Req", "r-1")])
        if p == "/redirect":
            return self.reply(302, {}, [("Location", "/nowhere")])
        if p == "/public":
            return self.reply(200, {"auth": auth})
        if p == "/form":
            return self.reply(200, {"form": {k: v[0] for k, v in parse_qs(raw).items()}})
        if auth != f"Bearer {TOKEN}":
            return self.reply(401, {"error": "no"})
        if p == "/orders":
            if not isinstance(body, dict) or type(body.get("userId")) is not int:
                return self.reply(422, {"got": body})
            return self.reply(201, {"id": 99, "items": [{"k": "a"}], "ok": True, "n": 1.5, "none": None})
        self.reply(200, {"id": 99, "tags": ["a", "b"], "name": "widget"})

    do_GET = do_POST = do_PUT = do_DELETE = do_any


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
            print("  rejected:", r.content[0].text[:120].replace("\n", " | "))

        print(len(await c.list_tools()), "tools")
        api = (await ok("register_api", name="shop", base_url=BASE))["id"]
        await ok("set_request_variables", api_id=api, variables={"password": PASSWORD})
        await ok("set_request_variables", api_id=api, variables={"page": "3", "q": "a b&c=d"}, secret=False)
        await ok("configure_auth", api_id=api, auth_type="bearer", credentials={"token": TOKEN})

        def step(method, url, asserts=(), extract=None, **request):
            return {"name": f"{method} {url}", "request": {"method": method, "url": url, **request},
                    "assertions": list(asserts), "extract": extract or {}}

        def case(name, *steps, test_type="happy_path"):
            return {"api_id": api, "name": name, "test_type": test_type, "steps": list(steps)}

        every_operator = [
            a("status", "equals", 200), a("status", "in", [200, 201]), a("status", "not_in", [500]), a("status", "less_than", 300),
            a("duration_ms", "less_than", 10000), a("headers.Content-Type", "contains", "json"), a("body", "type", "object"),
            a('body["id"]', "type", "integer"), a("body.id", "equals", 99), a("body.id", "not_equals", "99"), a("body.tags[1]", "equals", "b"),
            a("body.tags", "contains", "a"), a("body.tags", "equals", ["a", "b"]), a("body.name", "contains", "dge"), a("body", "contains", "name"),
            a("body.nope", "exists", False), a("body.nope", "not_equals", "x"), a("body.nope", "not_in", ["x"]), a("body.name", "exists")]
        wrong = [a("body.id", "equals", "99"), a("body.nope", "exists"), a("body.id", "type", "string"), a("body.tags", "contains", "z"),
                 a("status", "in", [201]), a("body.name", "not_equals", "widget"), a("body.nope", "equals", None), a("body.id", "less_than", 5)]
        cases = [
            case("operators pass", step("GET", "/item", every_operator)),
            case("operators fail", step("GET", "/item", wrong)),
            case("chain",
                 step("POST", "/login", [a("status", "equals", 200)],
                      {"auth_token": "body.data.access_token", "userId": "body.id", "sid": "cookies.sid", "rid": "headers.X-Req", "code": "status"},
                      body={"password": "{{password}}"}, use_auth=False),
                 step("POST", "/orders", [a("status", "equals", 201), a("body.n", "type", "number"), a("body.none", "type", "null"),
                                          a("body.ok", "type", "boolean"), a("body.items[0].k", "equals", "a"), a("body.items", "type", "array")],
                      headers={"Authorization": "Bearer {{auth_token}}"}, body={"userId": "{{userId|json}}", "who": "{{ rid }}-{{code}}"}),
                 step("GET", "/item", [a("status", "equals", 200)], params={"q": "{{q}}", "page": "{{page}}", "flag": True, "multi": [1, 2], "raw": "x & y=#z%", "sid": "{{sid}}"})),
            case("no credentials", step("GET", "/item", [a("status", "in", [401, 403])], use_auth=False), test_type="security"),
            case("bad token", step("GET", "/item", [a("status", "equals", 401)], headers={"Authorization": "Bearer nope"}, use_auth=False), test_type="security"),
            case("public", step("GET", "/public", [a("body.auth", "equals", None)], use_auth=False)),
            case("redirect", step("GET", "/redirect", [a("status", "equals", 302)])),
            case("implicit", step("GET", "/item")),
            case("form", step("POST", "/form", [a("body.form.p", "equals", "3"), a("body.form.s", "equals", "x y&z")],
                              headers={"Content-Type": "application/x-www-form-urlencoded"}, body={"p": "{{page}}", "s": "x y&z", "t": "{{password}}"}, use_auth=False)),
            case("malformed", step("POST", "/orders", [a("status", "equals", 422)], headers={"Content-Type": "application/json"}, body='{"unterminated": ')),
            case("typed secret", step("GET", "/item", [a("status", "equals", 200)], headers={"X-Note": PASSWORD})),
        ]
        suite = await ok("save_test_suite", name="Export / demo!", test_cases=cases)
        sid = suite["suite_id"]

        log.clear()
        run = await ok("run_test_suite", suite_id=sid)
        ours = list(log)
        failed_here = sorted(x["name"] for x in run["test_cases"] if x["status"] == "failed")
        assert failed_here == ["operators fail"], (failed_here, run)

        exp = await ok("export_postman_collection", suite_id=sid)
        path = pathlib.Path(exp["path"])
        text = path.read_text()
        collection = json.loads(text)
        schema = json.loads((DATA / "postman-collection-2.1.schema.json").read_text())
        errors = list(Draft7Validator(schema).iter_errors(collection))
        assert not errors, [e.message[:200] for e in errors[:3]]
        for secret in (TOKEN, PASSWORD, json.dumps(PASSWORD)[1:-1]):
            assert secret not in text, secret
        assert exp["request_count"] == 13, exp["request_count"]
        print("  to set:", exp["variables_to_set"], "| notes:", exp["notes"])
        assert sorted(exp["variables_to_set"]) == ["auth_token", "password"] or sorted(exp["variables_to_set"]) == ["password"], exp
        assert path.name.startswith("export-demo-"), path.name

        # Newman is optional: npm install -g newman
        if NEWMAN:
            out = pathlib.Path(ROOT, "newman.json")
            log.clear()
            proc = subprocess.run([NEWMAN, "run", str(path), "--env-var", f"auth_token={TOKEN}", "--env-var", f"password={PASSWORD}",
                                   "--reporters", "json", "--reporter-json-export", str(out)], capture_output=True, text=True, timeout=120)
            theirs = list(log)
            report = json.loads(out.read_text())["run"]
            failures = [(f["source"]["name"], f["error"].get("test"), f["error"]["message"][:90]) for f in report["failures"]]
            for f in failures:
                print("    newman FAIL", f[1])
            assert sorted(f[1].split(" ")[0] + " " + f[1].split(" ")[1] for f in failures) == sorted(f"{x['field']} {x['operator']}" for x in wrong), failures
            assert report["stats"]["assertions"]["total"] > 40

            # the same requests must have reached the server both ways
            def norm(entry):
                method, path_, query, body, auth, key = entry
                if path_ == "/form":  # "+" and "%20" both mean a space
                    body = parse_qs(body)
                return method, path_, query, body, auth
            for i, (x, y) in enumerate(zip(ours, theirs)):
                assert norm(x) == norm(y), (i, norm(x), norm(y))
            assert len(ours) == len(theirs) == 13, (len(ours), len(theirs))

        # other auth types export without leaking
        for auth_type, creds, secret in [("api_key", {"key": "k3y-SECRET-777"}, "k3y-SECRET-777"),
                                         ("basic", {"username": "bob", "password": "pw-SECRET-888"}, "pw-SECRET-888"),
                                         ("oauth2", {"token_url": f"{BASE}/t", "client_id": "c", "client_secret": "cs-SECRET-999"}, "cs-SECRET-999"),
                                         ("bearer", {"token": "{{auth_token}}", "prefix": "Token"}, None)]:
            await ok("configure_auth", api_id=api, auth_type=auth_type, credentials=creds)
            exp = await ok("export_postman_collection", suite_id=sid)
            col = json.loads(pathlib.Path(exp["path"]).read_text())
            assert not list(Draft7Validator(schema).iter_errors(col)), auth_type
            assert secret is None or secret not in json.dumps(col), auth_type
            print("  ", auth_type, "->", json.dumps(col["auth"])[:110])

        eid = run["execution_id"]
        s = await ok("get_test_summary", execution_id=eid)
        assert s["test_cases"] == {"total": 11, "passed": 10, "failed": 1, "skipped": 0} and s["pass_rate"] == 90.9, s
        assert s["steps"] == {"total": 13, "passed": 12, "failed": 1, "skipped": 0} and s["assertions"]["failed"] == 8, s
        assert s["by_test_type"]["security"]["passed"] == 2 and s["response_times"]["max_ms"] >= s["response_times"]["average_ms"] >= 0
        assert len(s["slowest_requests"]) == 5 and s["duration_ms"] >= 0 and s["regressions"] == {}

        j = await ok("export_test_results", execution_id=eid, format="json")
        data = json.loads(pathlib.Path(j["path"]).read_text())
        assert len(data["test_cases"]) == 11 and data["test_cases"][0]["steps"][0]["request"]["url"].startswith(BASE)
        assert TOKEN not in pathlib.Path(j["path"]).read_text() and j["content_truncated"] == (len(pathlib.Path(j["path"]).read_text()) > 20000)
        x = await ok("export_test_results", execution_id=eid, format="junit")
        root = ElementTree.fromstring(x["content"])
        assert root.get("tests") == "11" and root.get("failures") == "1"
        await ok("export_test_results", execution_id=eid, format="junit")
        for fmt in ("markdown", "json", "junit"):
            await ok("generate_test_report", execution_id=eid, format=fmt)
        db = sqlite3.connect(f"{ROOT}/app.db")
        rows = db.execute("select artifact_type, storage_path from execution_artifacts").fetchall()
        assert len(rows) == len(set(rows)) == 4, rows  # results.json, junit.xml, report .md and .json

        await bad("export_postman_collection", suite_id=str(uuid.uuid4()))
        await bad("export_test_results", execution_id=str(uuid.uuid4()), format="json")
        await bad("export_test_results", execution_id=eid, format="csv")
        await bad("get_test_summary", execution_id=str(uuid.uuid4()))
    assert "Traceback" not in pathlib.Path(ROOT, "server.log").read_text()
    print("ALL PASSED")



def test_export():
    asyncio.run(main())
