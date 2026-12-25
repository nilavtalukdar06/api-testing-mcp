import asyncio, base64, json, pathlib, sqlite3, threading, time, uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlsplit
from fastmcp import Client
from support import data_dir, server

ROOT = data_dir()
TOKEN, OTOKEN = "tok-ABCDEF-123456", "oauth-ZYXWVU-999999"
token_calls = []
class H(BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def reply(self, code, body, ctype="application/json", extra=()):
        data = body if isinstance(body, bytes) else json.dumps(body).encode()
        self.send_response(code); self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(data)))
        for k, v in extra: self.send_header(k, v)
        self.end_headers(); self.wfile.write(data)
    def do_any(self):
        u = urlsplit(self.path)
        raw = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        if u.path == "/api/login":
            return self.reply(200, {"data": {"access_token": TOKEN, "user": {"id": 42, "a.b": "dot"}}, "items": [{"id": "it-1"}]},
                              extra=[("Set-Cookie", "sid=cookie-abc123456; Path=/"), ("X-Request-Id", "req-1")])
        if u.path == "/oauth/token":
            token_calls.append(raw)
            return self.reply(200, {"access_token": OTOKEN, "expires_in": 3600})
        if u.path == "/api/redirect":
            return self.reply(302, {}, extra=[("Location", "http://example.invalid/")])
        if u.path == "/api/big":
            return self.reply(200, {"x": "a" * 1_200_000})
        if u.path == "/api/bin":
            return self.reply(200, b"\x00\x01\x02", "application/octet-stream")
        if u.path == "/api/slow":
            time.sleep(1); return self.reply(200, {})
        self.reply(200, {"method": self.command, "path": u.path, "query": parse_qs(u.query),
                         "headers": {k.lower(): v for k, v in self.headers.items()}, "body": raw.decode()})
    do_GET = do_POST = do_PUT = do_DELETE = do_any
srv = ThreadingHTTPServer(("127.0.0.1", 0), H)
threading.Thread(target=srv.serve_forever, daemon=True).start()
BASE = f"http://127.0.0.1:{srv.server_port}"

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
            print("  rejected:", r.content[0].text.replace(BASE, "")[:130].replace("\n", " | "))
        print(len(await c.list_tools()), "tools")

        # no api_id
        r = await ok("execute_request", method="get", url=f"{BASE}/echo?a=1", params={"b": [2, 3], "f": True}, headers={"Authorization": "Bearer caller-own-token"}, body={"k": "{{literal}}"})
        e = r["response_body"]
        assert e["query"] == {"a": ["1"], "b": ["2", "3"], "f": ["true"]} and e["body"] == '{"k": "{{literal}}"}', e
        assert "request_headers" not in r, r.keys()
        d = await ok("get_execution_details", execution_id=r["execution_id"])
        assert d["request_headers"]["Authorization"] == "***"
        await bad("extract_response_variables", execution_id=r["execution_id"], mappings={"a": "body.path"})

        api = (await ok("register_api", name="shop", base_url=f"{BASE}/api"))["id"]
        r = await ok("execute_request", method="POST", url="/login", api_id=api)
        assert r["status_code"] == 200 and r["environment"] is None
        ex = r["execution_id"]
        await bad("extract_response_variables", execution_id=ex, mappings={"ok": "body.items[0].id", "nope": "body.data.missing"})
        await bad("extract_response_variables", execution_id=ex, mappings={"x": "nonsense.path"})
        v = await ok("extract_response_variables", execution_id=ex, mappings={
            "access_token": "body.data.access_token", "user_id": "$.data.user.id", "dot": 'body.data.user["a.b"]',
            "item": "body.items[0].id", "rid": "headers.X-Request-Id", "sid": "cookies.sid", "code": "status"}, secret=None)
        assert v["environment"] == "default", v
        flags = {x["key"]: x["is_secret"] for x in v["variables"]}
        assert flags["access_token"] and flags["sid"] and not flags["user_id"], flags
        d = await ok("get_execution_details", execution_id=ex)
        assert TOKEN not in json.dumps(d) and "cookie-abc123456" not in json.dumps(d), d

        await ok("configure_auth", api_id=api, auth_type="bearer", credentials={"token": "{{access_token}}"})
        r = await ok("execute_request", method="GET", url="users/{{user_id}}", api_id=api, params={"q": "{{item}}"}, headers={"X-T": "{{access_token}}"})
        e = r["response_body"]
        assert e["path"] == "/api/users/42" and e["query"] == {"q": ["it-1"]}
        assert e["headers"]["authorization"] == "Bearer ***" and e["headers"]["x-t"] == "***", e
        assert TOKEN not in json.dumps(r)
        r = await ok("execute_request", method="GET", url="/x", api_id=api, use_auth=False)
        assert "authorization" not in r["response_body"]["headers"]
        r = await ok("execute_request", method="GET", url="/x", api_id=api, headers={"authorization": "Bearer mine"})
        assert r["response_body"]["headers"]["authorization"] == "Bearer mine"

        # credentials must not leave the API's origin
        await bad("execute_request", method="GET", url="http://example.invalid/steal", api_id=api)
        await bad("execute_request", method="GET", url=f"http://127.0.0.1:1/?t={{{{access_token}}}}", api_id=api)
        await bad("execute_request", method="GET", url="/x/{{nope}}", api_id=api)
        await bad("execute_request", method="GET", url="/relative")
        r = await ok("execute_request", method="GET", url="/redirect", api_id=api)
        assert r["status_code"] == 302

        await ok("configure_auth", api_id=api, auth_type="api_key", credentials={"key": "k3y-SECRET-777", "name": "api_key", "in": "query"})
        r = await ok("execute_request", method="GET", url="/x", api_id=api)
        assert r["response_body"]["query"] == {"api_key": ["***"]} and "k3y-SECRET" not in json.dumps(r), r
        await ok("configure_auth", api_id=api, auth_type="basic", credentials={"username": "bob", "password": "hunter2-long"})
        r = await ok("execute_request", method="GET", url="/x", api_id=api)
        assert base64.b64encode(b"bob:hunter2-long").decode() not in json.dumps(r) and r["response_body"]["headers"]["authorization"] == "Basic ***"
        await ok("configure_auth", api_id=api, auth_type="oauth2", credentials={"token_url": f"{BASE}/oauth/token", "client_id": "cid", "client_secret": "csecret-123456"})
        for _ in range(2):
            r = await ok("execute_request", method="GET", url="/x", api_id=api)
            assert r["response_body"]["headers"]["authorization"] == "Bearer ***" and OTOKEN not in json.dumps(r), r
        assert len(token_calls) == 1, token_calls
        await bad("configure_auth", api_id=api, auth_type="basic", credentials={"username": "bob", "pasword": "zzz-very-secret"})
        await ok("configure_auth", api_id=api, auth_type="none", credentials={})
        assert "authorization" not in (await ok("execute_request", method="GET", url="/x", api_id=api))["response_body"]["headers"]

        await ok("set_request_variables", api_id=api, variables={"page": "2"}, secret=False)
        r = await ok("execute_request", method="POST", url="/x", api_id=api, headers={"Content-Type": "application/x-www-form-urlencoded"}, body={"p": "{{page}}"})
        assert r["response_body"]["body"] == "p=2"

        r = await ok("execute_request", method="GET", url="/big", api_id=api)
        assert r["body_truncated"] and len(r["response_body"]) == 20_000
        await bad("extract_response_variables", execution_id=r["execution_id"], mappings={"x": "body.x"})
        d = await ok("get_execution_details", execution_id=r["execution_id"])
        assert d["body_truncated"] and len(d["response_body"]) == 1024 * 1024
        r = await ok("execute_request", method="GET", url="/bin", api_id=api)
        assert r["response_body"].startswith("<binary body: 3 bytes"), r
        r = await ok("execute_request", method="GET", url="http://127.0.0.1:1/")
        assert r["status_code"] is None and "ConnectError" in r["error"], r

        start = time.time()
        b = (await ok("execute_batch_requests", requests=[{"method": "GET", "url": "/slow", "api_id": api} for _ in range(8)]
             + [{"method": "GET", "url": "/{{nope}}", "api_id": api}, {"method": "GET", "url": "http://127.0.0.1:1/"}]))["result"]
        took = time.time() - start
        assert [x["index"] for x in b] == list(range(10)) and took < 4, took
        assert all(x["result"]["status_code"] == 200 for x in b[:8]) and b[8]["error"] and b[8]["result"] is None and b[9]["result"]["error"]
        await bad("execute_batch_requests", requests=[])
        await bad("get_execution_details", execution_id=str(uuid.uuid4()))

        db = sqlite3.connect(f"{ROOT}/app.db")
        dump = "\n".join(db.iterdump())
        for s in (TOKEN, OTOKEN, "k3y-SECRET-777", "hunter2-long", "csecret-123456", "cookie-abc123456", "caller-own-token"):
            assert s not in dump, s
        await ok("unregister_api", api_id=api)
        counts = [db.execute(f"select count(*) from {x} {w}").fetchone()[0] for x, w in
                  (("request_executions", "where api_id is not null"), ("auth_profiles", ""), ("environments", ""), ("environment_variables", ""))]
        assert counts == [0, 0, 0, 0], counts
    log = pathlib.Path(ROOT, "server.log").read_text()
    assert "Traceback" not in log
    print("ALL PASSED")

def test_requests():
    asyncio.run(main())
