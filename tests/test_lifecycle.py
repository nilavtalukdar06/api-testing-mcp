"""Editing, deleting, setup and cleanup, coverage, history, protected specs."""

import asyncio
import json
import pathlib
import sqlite3
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from fastmcp import Client
from support import data_dir, server

KEY = "k3y-SECRET-777"
OK = {"200": {"description": "ok"}}
SPEC = {
    "openapi": "3.0.3",
    "info": {"title": "t", "version": "1"},
    "servers": [{"url": "/v1"}],
    "components": {"securitySchemes": {"k": {"type": "apiKey", "in": "header", "name": "X-API-Key"}}},
    "paths": {
        "/items": {"get": {"security": [{"k": []}], "responses": OK}, "post": {"responses": OK}},
        "/items/{id}": {"get": {"responses": OK}, "delete": {"responses": OK}},
        "/health": {"get": {"responses": OK}},
        "/login": {"post": {"responses": OK, "requestBody": {"content": {
            "application/x-www-form-urlencoded": {"schema": {
                "type": "object", "required": ["username", "password"],
                "properties": {"username": {"type": "string", "minLength": 2}, "password": {"type": "string"},
                               "age": {"type": "integer"}}}}}}}},
    },
}


class Api:
    """A mock API that records requests and creates and deletes items."""

    def __init__(self):
        self.log, self.items, self.fail_login = [], set(), False
        outer = self

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *args):
                pass

            def do_any(self):
                self.rfile.read(int(self.headers.get("Content-Length", 0)))
                key = self.headers.get("X-API-Key")
                outer.log.append((self.command, self.path, key))
                status, body = outer.answer(self.command, self.path, key)
                data = json.dumps(body).encode()
                self.send_response(status)
                if status == 302:
                    self.send_header("Location", body)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)

            do_GET = do_POST = do_DELETE = do_any

        self.http = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        threading.Thread(target=self.http.serve_forever, daemon=True).start()
        self.url = f"http://127.0.0.1:{self.http.server_port}"
        self.elsewhere = None

    def answer(self, method, path, key):
        if path == "/private/openapi.json":
            return (200, SPEC) if key == KEY else (401, {})
        if path == "/moved/openapi.json":
            return (302, f"{self.elsewhere}/x") if key == KEY else (401, {})
        if path == "/login":
            return (500, {}) if self.fail_login else (200, {"token": "tok-123456789"})
        if path == "/slow":
            time.sleep(0.4)
        if method == "POST":
            self.items.add(7)
            return 200, {"id": 7}
        if method == "DELETE":
            self.items.discard(int(path.rsplit("/", 1)[1]))
        return 200, {"path": path}


def step(method, url, *assertions, **extra):
    return {
        "name": f"{method} {url}",
        "request": {"method": method, "url": url},
        "assertions": [{"field": f, "operator": o, "expected": e} for f, o, e in assertions],
        **extra,
    }


STATUS = ("status", "equals", 200)


def scenario(body):
    """Run an async test with a connected client and two mock servers."""

    def test():
        async def main():
            root = data_dir()
            async with Client(server(root)) as client:

                async def ok(tool, **args):
                    r = await client.call_tool(tool, args, raise_on_error=False)
                    assert not r.is_error, (tool, r.content[0].text)
                    data = r.structured_content
                    return data["result"] if list(data) == ["result"] else data

                async def bad(tool, text, **args):
                    r = await client.call_tool(tool, args, raise_on_error=False)
                    assert r.is_error, (tool, args)
                    assert text in r.content[0].text, r.content[0].text

                mock, other = Api(), Api()
                mock.elsewhere = other.url
                api = (await ok("register_api", name="shop", base_url=mock.url))["id"]

                def case(name, *steps, **extra):
                    return {"api_id": api, "name": name, "test_type": "happy_path",
                            "steps": list(steps), **extra}

                await body(ok, bad, mock, other, api, case, root)
            assert "Traceback" not in pathlib.Path(root, "server.log").read_text()

        asyncio.run(main())

    test.__name__ = body.__name__
    test.__doc__ = body.__doc__
    return test


@scenario
async def test_setup_and_cleanup(ok, bad, mock, other, api, case, root):
    login = case("login", step("GET", "/login", STATUS, extract={"token": "body.token"}), phase="setup")
    create = case("create", step("POST", "/items", STATUS, extract={"item": "body.id"}),
                  step("GET", "/x/{{token}}", STATUS), step("GET", "/x", ("status", "equals", 999)))
    isolated = case("isolated", step("GET", "/x/{{item}}", STATUS))
    remove = case("remove", step("DELETE", "/items/{{item}}", STATUS), phase="cleanup")
    # Listed out of order on purpose: the phase decides.
    suite = await ok("save_test_suite", name="s", test_cases=[remove, create, isolated, login])
    sid = suite["suite_id"]
    ids = {c["name"]: c["test_case_id"] for c in suite["test_cases"]}

    run = await ok("run_test_suite", suite_id=sid)
    assert (run["total"], run["passed"], run["failed"]) == (2, 0, 2)
    assert mock.log[0][1] == "/login" and mock.log[-1][:2] == ("DELETE", "/items/7")
    assert mock.items == set()  # cleaned up although the test failed
    errors = {c["name"]: c["steps"][0]["error"] for c in run["test_cases"] if c["steps"]}
    assert "{{item}}" in errors["isolated"]  # tests do not see each other's values

    summary = await ok("get_test_summary", execution_id=run["execution_id"])
    assert summary["by_test_type"]["happy_path"]["total"] == 2
    again = await ok("rerun_failed_tests", execution_id=run["execution_id"])
    assert again["total"] == 2 and mock.items == set()
    alone = await ok("run_test_case", test_case_id=ids["create"])
    assert alone["total"] == 1 and mock.items == set()
    await bad("create_baseline", "nothing to keep", suite_id=sid, execution_id=run["execution_id"])

    collection = json.loads((await ok("export_postman_collection", suite_id=sid))["content"])
    assert [f["name"] for f in collection["item"]] == ["login", "create", "isolated", "remove"]
    assert (await ok("get_test_case", test_case_id=ids["create"]))["requires_variables"] == []

    mock.fail_login = True
    run = await ok("run_test_suite", suite_id=sid)
    assert run["status"] == "failed" and run["not_run"] == 2
    assert run["test_cases"][0]["phase"] == "setup"
    await bad("rerun_failed_tests", "Setup failed", execution_id=run["execution_id"])


@scenario
async def test_cleanup_runs_after_stop(ok, bad, mock, other, api, case, root):
    cases = [case("make", step("POST", "/items", extract={"item": "body.id"}))]
    cases += [case(f"slow {i}", step("GET", "/slow")) for i in range(10)]
    cases += [case("remove", step("DELETE", "/items/{{item}}"), phase="cleanup")]
    suite = await ok("save_test_suite", name="s", test_cases=cases)
    run = await ok("run_test_suite", suite_id=suite["suite_id"], wait_seconds=0.6)
    assert run["status"] == "running" and mock.items == {7}
    first = suite["test_cases"][0]["test_case_id"]
    await bad("delete_test_suite", "still running", suite_id=suite["suite_id"])
    await bad("update_test_case", "still running", test_case_id=first, steps=[step("GET", "/a")])
    stopped = await ok("stop_test_execution", execution_id=run["execution_id"])
    assert stopped["status"] == "cancelled" and stopped["not_run"] > 5
    assert mock.items == set()


@scenario
async def test_edit_and_delete_suite(ok, bad, mock, other, api, case, root):
    suite = await ok("save_test_suite", name="s", test_cases=[
        case("a", step("GET", "/a", STATUS, ("body.path", "equals", "/wrong")), step("GET", "/b", STATUS)),
        case("b", step("GET", "/b", STATUS))])
    sid = suite["suite_id"]
    a, b = (c["test_case_id"] for c in suite["test_cases"])
    first = await ok("run_test_suite", suite_id=sid)
    assert first["failed"] == 1

    got = await ok("get_test_case", test_case_id=a)
    got["steps"][0]["assertions"][1]["expected"] = "/a"
    fixed = await ok("update_test_case", test_case_id=a, name="A", steps=got["steps"])
    assert fixed["name"] == "A" and fixed["steps"] == got["steps"]
    second = await ok("run_test_suite", suite_id=sid)
    assert second["passed"] == 2
    base = await ok("create_baseline", suite_id=sid, execution_id=second["execution_id"])

    # Adding a step does not rewrite how finished runs are reported.
    await ok("update_test_case", test_case_id=a, steps=[*got["steps"], step("GET", "/c", STATUS)])
    old = await ok("get_test_results", execution_id=second["execution_id"])
    assert {c["status"] for c in old["test_cases"]} == {"passed"}
    third = await ok("run_test_suite", suite_id=sid)
    report = await ok("detect_regressions", current_execution_id=third["execution_id"], baseline_id=base["baseline_id"])
    assert not report["regressed"] and report["compared_cases"] == 2
    await ok("update_test_case", test_case_id=a, steps=[step("GET", "/a", STATUS)])
    assert len((await ok("get_test_case", test_case_id=a))["steps"]) == 1

    await ok("update_test_case", test_case_id=b, is_enabled=False, priority="low")
    assert (await ok("run_test_suite", suite_id=sid))["total"] == 1
    await bad("update_test_case", "Nothing to change", test_case_id=b)

    # What get_test_case returns can be saved again, for example as a copy.
    more = await ok("add_test_cases", suite_id=sid, test_cases=[await ok("get_test_case", test_case_id=a)])
    assert [c["name"] for c in more["test_cases"]] == ["A", "b", "A"]
    second_api = (await ok("register_api", name="other", base_url=mock.url))["id"]
    await bad("add_test_cases", "same API", suite_id=sid, test_cases=[{**case("x", step("GET", "/")), "api_id": second_api}])

    await ok("delete_baseline", baseline_id=base["baseline_id"])
    assert (await ok("list_test_suites", api_id=api))[0]["baselines"] == []
    gone = await ok("delete_test_suite", suite_id=sid)
    assert gone["also_deleted"] == {"test_cases": 3, "test_executions": 4, "baselines": 0}
    await ok("save_test_suite", name="s", test_cases=[case("a", step("GET", "/a"))])
    db = sqlite3.connect(f"{root}/app.db")
    assert db.execute("select count(*) from step_results").fetchone() == (0,)


@scenario
async def test_environment_changes_and_secrets(ok, bad, mock, other, api, case, root):
    env = (await ok("register_environment", api_id=api, name="dev", base_url=mock.url,
                    variables={"password": "hunter2-long"}))["id"]
    await ok("set_request_variables", api_id=api, variables={"page": "1"}, secret=False)
    await ok("configure_auth", api_id=api, auth_type="api_key", credentials={"key": KEY})
    target = {"api_id": api, "environment_id": env}

    same = await ok("update_environment", **target, name="local", base_url=f"{mock.url}/v1")
    assert same["name"] == "local" and not same["secrets_removed"] and len(same["variables"]) == 2
    await bad("update_environment", "keep_secrets", **target, base_url=other.url)
    await ok("execute_request", method="GET", url="/x", api_id=api)
    assert mock.log[-1] == ("GET", "/v1/x", KEY) and other.log == []

    moved = await ok("update_environment", **target, base_url=other.url, keep_secrets=False)
    assert moved["secrets_removed"] and [v["key"] for v in moved["variables"]] == ["page"]
    await ok("execute_request", method="GET", url="/x", api_id=api)
    assert other.log == [("GET", "/x", None)]
    await ok("configure_auth", api_id=api, auth_type="api_key", credentials={"key": KEY})
    kept = await ok("update_environment", **target, base_url=mock.url, keep_secrets=True)
    assert not kept["secrets_removed"]
    await ok("execute_request", method="GET", url="/x", api_id=api)
    assert mock.log[-1] == ("GET", "/x", KEY)

    left = await ok("delete_request_variable", api_id=api, name="page")
    assert left["variables"] == []
    await bad("delete_request_variable", "no variable", api_id=api, name="page")

    second = (await ok("register_environment", api_id=api, name="two", base_url=mock.url))["id"]
    await bad("update_environment", "already has", api_id=api, environment_id=second, name="local")
    suite = await ok("save_test_suite", name="s", test_cases=[case("a", step("GET", "/a"))])
    await ok("run_test_suite", suite_id=suite["suite_id"])
    await bad("delete_environment", "active environment", **target)
    await ok("switch_environment", api_id=api, environment_id=second)
    gone = await ok("delete_environment", **target)
    assert gone["also_deleted"]["test_executions"] == 1
    await ok("delete_environment", api_id=api, environment_id=second)  # the last one
    details = await ok("update_api", api_id=api, name="renamed", base_url=other.url, description="d")
    assert details["effective_base_url"] == other.url and details["environments"] == []
    await ok("register_api", name="shop", base_url=mock.url)
    await bad("update_api", "already exists", api_id=api, name="shop")


@scenario
async def test_spec_behind_a_login(ok, bad, mock, other, api, case, root):
    url = f"{mock.url}/private/openapi.json"
    await bad("discover_api", "configure_auth", api_id=api, spec_url=url)
    await ok("configure_auth", api_id=api, auth_type="api_key", credentials={"key": KEY})
    assert (await ok("discover_api", api_id=api, spec_url=url))["endpoint_count"] == 6
    assert not (await ok("refresh_api_schema", api_id=api))["changed"]
    # Credentials go to the API's own server only, and never through a redirect.
    await bad("discover_api", "HTTP 401", api_id=api, spec_url=f"{other.url}/private/openapi.json")
    await bad("discover_api", "HTTP 302", api_id=api, spec_url=f"{mock.url}/moved/openapi.json")
    assert [entry for entry in other.log if entry[2]] == []


@scenario
async def test_coverage(ok, bad, mock, other, api, case, root):
    await ok("configure_auth", api_id=api, auth_type="api_key", credentials={"key": KEY})
    await ok("discover_api", api_id=api, spec_url=f"{mock.url}/private/openapi.json")
    empty = await ok("get_test_coverage", api_id=api)
    assert (empty["endpoints"], empty["tested"], empty["coverage_percent"]) == (6, 0, 0.0)

    everything = await ok("generate_test_cases", api_id=api, endpoints=["GET /items"],
                          test_types=["happy_path", "security"])
    drafts = [c["draft_id"] for c in everything["test_cases"]]
    suite = await ok("save_test_suite", name="s", test_cases=[
        *drafts,
        case("by url", step("DELETE", "/v1/items/{{id}}?x=1"), step("GET", "/nowhere"), step("POST", "/v1/login")),
        case("off", step("GET", "/v1/health")),
        case("setup", step("POST", "/v1/items"), phase="setup")])
    off = next(c for c in suite["test_cases"] if c["name"] == "off")
    await ok("update_test_case", test_case_id=off["test_case_id"], is_enabled=False)
    report = await ok("get_test_coverage", api_id=api)
    assert report["fully_tested"] == ["GET /items", "DELETE /items/{id}"]
    assert [p["endpoint"] for p in report["partly_tested"]] == ["POST /login"]
    assert sorted(report["untested"]) == ["GET /health", "GET /items/{id}", "POST /items"]
    assert report["not_in_spec"] == ["GET /nowhere"] and report["coverage_percent"] == 50.0


@scenario
async def test_login_form_cases(ok, bad, mock, other, api, case, root):
    await ok("configure_auth", api_id=api, auth_type="api_key", credentials={"key": KEY})
    await ok("discover_api", api_id=api, spec_url=f"{mock.url}/private/openapi.json")
    made = await ok("generate_test_cases", api_id=api, endpoints=["POST /login"], test_types=["happy_path", "edge_case"])
    happy, *edge = made["test_cases"]
    body = happy["steps"][0]["request"]["body"]
    assert (body["username"], body["password"]) == ("{{username}}", "{{password}}")
    several = await ok("generate_test_cases", api_id=api, endpoints=["DELETE /items/{id}", "GET /items"], test_types=["happy_path", "security"])
    assert several["test_cases"][-1]["name"].startswith("DELETE /items/{id}")
    # A form holds only text, so null and "a number, not a string" mean nothing.
    assert sorted(c["name"].removeprefix("POST /login: ") for c in edge) == [
        "body age: wrong type", "body username: shorter than minLength", "empty body object",
        "missing body field password", "missing body field username"]


@scenario
async def test_history(ok, bad, mock, other, api, case, root):
    suite = await ok("save_test_suite", name="s", test_cases=[case("a", step("GET", "/a"))])
    runs = [(await ok("run_test_suite", suite_id=suite["suite_id"]))["execution_id"] for _ in range(3)]
    base = await ok("create_baseline", suite_id=suite["suite_id"], execution_id=runs[0])
    report = pathlib.Path((await ok("generate_test_report", execution_id=runs[1]))["path"])
    await ok("execute_request", method="GET", url="/x", api_id=api)

    listed = await ok("list_test_executions", api_id=api)
    assert [e["execution_id"] for e in listed] == runs[::-1]
    assert [e["is_baseline"] for e in listed] == [False, False, True]
    assert len(await ok("list_test_executions", api_id=api, limit=1)) == 1

    nothing = await ok("clear_history", older_than_days=1)
    assert nothing["test_executions"] == nothing["request_executions"] == 0 and report.exists()
    second = (await ok("register_api", name="other", base_url=mock.url))["id"]
    assert (await ok("clear_history", older_than_days=0, api_id=second))["test_executions"] == 0
    cleared = await ok("clear_history", older_than_days=0, api_id=api)
    assert cleared == {"test_executions": 2, "request_executions": 1, "report_files": 1, "kept_for_baselines": 1}
    assert not report.exists()
    assert [e["execution_id"] for e in await ok("list_test_executions", api_id=api)] == runs[:1]
    again = await ok("run_test_suite", suite_id=suite["suite_id"])
    compared = await ok("detect_regressions", current_execution_id=again["execution_id"], baseline_id=base["baseline_id"])
    assert compared["compared_cases"] == 1
