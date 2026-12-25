"""What a server finds after another one exited in the middle of its work."""

import asyncio
import pathlib
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from cryptography.fernet import Fernet
from fastmcp import Client
from support import data_dir, server


class Slow(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        time.sleep(0.3)
        self.send_response(200)
        self.send_header("Content-Length", "2")
        self.end_headers()
        self.wfile.write(b"{}")


async def call(client, tool, **args):
    result = await client.call_tool(tool, args, raise_on_error=False)
    if result.is_error:
        return result.content[0].text
    data = result.structured_content
    return data["result"] if list(data) == ["result"] else data


async def start_run(client, url):
    api = (await call(client, "register_api", name="a", base_url=url))["id"]
    await call(client, "configure_auth", api_id=api, auth_type="bearer", credentials={"token": "tok-123456"})
    step = {"name": "s", "request": {"method": "GET", "url": "/"}}
    cases = [{"api_id": api, "name": f"c{i}", "test_type": "happy_path", "steps": [step]} for i in range(30)]
    suite = await call(client, "save_test_suite", name="s", test_cases=cases)
    run = await call(client, "run_test_suite", suite_id=suite["suite_id"], wait_seconds=0.5)
    assert run["status"] == "running"
    return api, run


def test_restart():
    async def main():
        http = ThreadingHTTPServer(("127.0.0.1", 0), Slow)
        threading.Thread(target=http.serve_forever, daemon=True).start()
        root = data_dir()
        async with Client(server(root)) as first:
            api, run = await start_run(first, f"http://127.0.0.1:{http.server_port}")
            # A second server must leave the run of a living one alone.
            async with Client(server(root)) as second:
                seen = await call(second, "get_test_results", execution_id=run["execution_id"])
                assert seen["status"] == "running"
        async with Client(server(root)) as later:
            seen = await call(later, "get_test_results", execution_id=run["execution_id"])
            assert seen["status"] == "cancelled" and seen["not_run"] > 0
            assert isinstance(await call(later, "delete_test_suite", suite_id=run["suite_id"]), dict)

        key = pathlib.Path(root, ".secret.key")
        for value, message in ((Fernet.generate_key(), "different encryption key"), (b"junk", "key is not valid")):
            key.write_bytes(value)
            async with Client(server(root)) as client:
                error = await call(client, "execute_request", method="GET", url="/", api_id=api)
                assert message in error, error
        key.write_bytes(Fernet.generate_key())
        async with Client(server(root)) as client:
            await call(client, "configure_auth", api_id=api, auth_type="bearer", credentials={"token": "tok-1234567"})
            sent = await call(client, "execute_request", method="GET", url="/", api_id=api)
            assert sent["status_code"] == 200, sent

    asyncio.run(main())
