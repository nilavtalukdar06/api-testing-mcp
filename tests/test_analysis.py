import asyncio, json, pathlib, sqlite3, threading, time, uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from xml.etree import ElementTree
from fastmcp import Client
from support import data_dir, server

ROOT = data_dir()
TOKEN = "tok-SECRET-123456"
state = {"v": 1}
V1 = {"id": 1, "name": "a", "tags": [{"k": "x", "n": 1}], "note": None, "stamp": "t1"}


class H(BaseHTTPRequestHandler):
    def log_message(self, *a): pass

    def reply(self, code, obj):
        data = json.dumps(obj).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        p, v2 = self.path, state["v"] == 2
        if p == "/slow":
            time.sleep(0.5)
            return self.reply(200, {})
        if p == "/item":  # loses a field, changes a type, gains a field
            return self.reply(200, {"id": "1", "tags": [{"k": "x"}], "note": "now set", "stamp": "t2", "extra": 1} if v2 else V1)
        if p == "/grows":  # additive only
            return self.reply(200, {"a": 1, "b": 2} if v2 else {"a": 1})
        if p == "/breaks":
            return self.reply(500, {"error": "boom"}) if v2 else self.reply(200, {"ok": True})
        if p == "/flag":  # same shape, a value an assertion depends on
            return self.reply(200, {"active": not v2})
        if p == "/admin":  # security hole appears in v2
            return self.reply(200, {"token": TOKEN}) if v2 else self.reply(401, {})
        if p == "/stable":  # values differ, structure does not
            return self.reply(200, {"now": time.time(), "items": []} if v2 else {"now": 1, "items": [{"q": 1}]})
        if p == "/open":
            return self.reply(200, {})
        if p == "/denied":
            return self.reply(403, {})
        if p == "/bad":
            return self.reply(422, {"detail": "no"})
        self.reply(404, {})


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

        def case(name, url, asserts, test_type="happy_path", priority="high", **step):
            return {"api_id": api, "name": name, "test_type": test_type, "priority": priority,
                    "steps": [{"name": url, "request": {"method": "GET", "url": url}, "assertions": asserts, **step}]}

        ok200 = [a("status", "equals", 200)]
        cases = [case("item", "/item", ok200), case("grows", "/grows", ok200), case("breaks", "/breaks", ok200),
                 case("flag", "/flag", [*ok200, a("body.active", "equals", True)], priority="medium"),
                 case("admin", "/admin", [a("status", "in", [401, 403])], "security", "critical"),
                 case("stable", "/stable", ok200)]
        suite = await ok("save_test_suite", name="reg", test_cases=cases)
        sid = suite["suite_id"]
        ids = {x["name"]: x["test_case_id"] for x in suite["test_cases"]}

        first = await ok("run_test_suite", suite_id=sid)
        assert first["passed"] == 6, first
        base = await ok("create_baseline", suite_id=sid, execution_id=first["execution_id"])
        assert base["case_count"] == 6 and base["excluded"] == [] and base["name"].startswith("reg "), base
        listed = (await ok("list_test_suites", api_id=api))[0]
        assert listed["baselines"][0]["baseline_id"] == base["baseline_id"]

        same = await ok("run_test_suite", suite_id=sid)
        r = await ok("detect_regressions", current_execution_id=same["execution_id"], baseline_id=base["baseline_id"])
        assert not r["regressed"] and r["compared_cases"] == 6, r
        assert (await ok("analyze_failure", execution_id=same["execution_id"]))["summary"] == "No failed test cases."
        await bad("get_failure_details", test_case_id=ids["item"])

        state["v"] = 2
        run = await ok("run_test_suite", suite_id=sid)
        r = await ok("detect_regressions", current_execution_id=run["execution_id"], baseline_id=base["baseline_id"])
        got = {(x["name"], x["type"], x["severity"]) for x in r["regressions"]}
        for x in r["regressions"]:
            print("   ", x["severity"], x["type"], x["name"], "-", x["detail"][:150])
        assert got == {("admin", "status_change", "critical"), ("breaks", "status_change", "critical"),
                       ("item", "schema_change", "high"), ("grows", "schema_change", "low"),
                       ("flag", "behavior_change", "medium")}, got
        assert TOKEN not in json.dumps(r)
        item = next(x for x in r["regressions"] if x["name"] == "item")["detail"]
        assert "body.id was number, now string" in item and "body.name was removed" in item and "body.tags[].n was removed" in item and "note" not in item, item
        again = await ok("detect_regressions", current_execution_id=run["execution_id"], baseline_id=base["baseline_id"])
        assert again["regressions"] == r["regressions"]

        an = await ok("analyze_failure", execution_id=run["execution_id"])
        print("  ", an["summary"], [(x["category"], x["count"]) for x in an["categories"]])
        assert [x["category"] for x in an["categories"]] == ["security_gap", "server_error", "response_mismatch"], an

        d = await ok("get_failure_details", test_case_id=ids["breaks"])
        assert d["category"] == "server_error" and d["steps"][0]["response"]["body"] == {"error": "boom"}, d
        assert [h["status"] for h in d["history"]] == ["failed", "passed", "passed"] and d["latest_status"] == "failed", d
        assert TOKEN not in json.dumps(await ok("get_failure_details", test_case_id=ids["admin"]))

        for fmt in ("markdown", "junit", "json"):
            rep = await ok("generate_test_report", execution_id=run["execution_id"], format=fmt)
            path = pathlib.Path(rep["path"])
            assert path.read_text() == rep["content"] and path.parent == pathlib.Path(ROOT).resolve() / "reports", rep["path"]
            assert TOKEN not in rep["content"]
            if fmt == "markdown":
                print(rep["content"][:900])
                assert "## Regressions" in rep["content"]
            elif fmt == "junit":
                root = ElementTree.fromstring(rep["content"])
                assert root.get("tests") == "6" and root.get("failures") == "3"
            else:
                assert len(json.loads(rep["content"])["cases"]) == 6
        await ok("generate_test_report", execution_id=run["execution_id"])

        partial = await ok("create_baseline", suite_id=sid, execution_id=run["execution_id"], name="v2")
        assert partial["case_count"] == 3 and len(partial["excluded"]) == 3, partial

        # every other category
        setup = [case("missing", "/x/{{nope}}", ok200), case("down", "/open", ok200), case("denied", "/denied", ok200),
                 case("gone", "/gone", ok200), case("refused", "/bad", ok200), case("accepted", "/open", [a("status", "in", [400, 422])], "edge_case"),
                 case("slow", "/slow", ok200, timeout_ms=100), case("extract", "/open", ok200, extract={"x": "body.id"})]
        s2 = await ok("save_test_suite", name="cats", test_cases=setup)
        run2 = await ok("run_test_suite", suite_id=s2["suite_id"])
        an = await ok("analyze_failure", execution_id=run2["execution_id"])
        found = {x["cases"][0]["name"]: x["category"] for x in an["categories"] for _ in [0]}
        allc = {cs["name"]: x["category"] for x in an["categories"] for cs in x["cases"]}
        print("  ", allc)
        assert allc == {"missing": "missing_variable", "denied": "authentication", "gone": "not_found", "refused": "rejected_request",
                        "accepted": "validation_gap", "slow": "timeout", "extract": "extraction_failed"}, allc
        env = await ok("register_environment", api_id=api, name="down", base_url="http://127.0.0.1:1")
        run3 = await ok("run_test_case", test_case_id=ids["stable"])
        await ok("switch_environment", api_id=api, environment_id=env["id"])
        run4 = await ok("run_test_suite", suite_id=sid)
        an = await ok("analyze_failure", execution_id=run4["execution_id"])
        assert [x["category"] for x in an["categories"]] == ["unreachable"], an
        r = await ok("detect_regressions", current_execution_id=run4["execution_id"], baseline_id=base["baseline_id"])
        assert r["notes"] and r["regressed"], r
        r = await ok("detect_regressions", current_execution_id=run3["execution_id"], baseline_id=base["baseline_id"])
        assert r["compared_cases"] == 1 and len(r["not_compared"]) == 5, r

        await bad("create_baseline", suite_id=s2["suite_id"], execution_id=first["execution_id"])
        await bad("create_baseline", suite_id=sid, execution_id=run4["execution_id"])
        await bad("detect_regressions", current_execution_id=run2["execution_id"], baseline_id=base["baseline_id"])
        await bad("detect_regressions", current_execution_id=run["execution_id"], baseline_id=str(uuid.uuid4()))
        await bad("analyze_failure", execution_id=str(uuid.uuid4()))
        await bad("get_failure_details", test_case_id=str(uuid.uuid4()))

        db = sqlite3.connect(f"{ROOT}/app.db")
        n = lambda t: db.execute(f"select count(*) from {t}").fetchone()[0]
        assert n("execution_artifacts") == 3 and n("test_baselines") == 2 and n("regression_results") > 0
        await ok("unregister_api", api_id=api)
        assert [n(x) for x in ("test_baselines", "baseline_results", "regression_results", "execution_artifacts")] == [0] * 4
    assert "Traceback" not in pathlib.Path(ROOT, "server.log").read_text()
    print("ALL PASSED")



def test_analysis():
    asyncio.run(main())
