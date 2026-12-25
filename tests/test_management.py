from cryptography.fernet import Fernet
import asyncio, os, sqlite3, stat, uuid
from fastmcp import Client
from support import data_dir, server

ROOT = data_dir()

async def main():
    transport = server(ROOT)
    async with Client(transport) as c:
        async def call(tool, **args):
            r = await c.call_tool(tool, args, raise_on_error=False)
            text = r.content[0].text if r.content else ""
            return r.is_error, r.structured_content, text
        async def ok(tool, **args):
            err, data, text = await call(tool, **args)
            assert not err, (tool, text)
            return data
        async def bad(tool, **args):
            err, _, text = await call(tool, **args)
            assert err, (tool, args)
            print("  rejected:", text.splitlines()[0][:110])

        print([t.name for t in await c.list_tools()])
        a = await ok("register_api", name="shop", base_url="https://api.shop.test/", spec_url="https://api.shop.test/openapi.json?v=1")
        api = a["id"]
        assert a["base_url"] == a["effective_base_url"] == "https://api.shop.test"
        b = await ok("register_api", name="blog", base_url="http://localhost:8000")
        dev = await ok("register_environment", api_id=api, name="dev", base_url="http://localhost:3000", variables={"TOKEN": "s3cr3t-value"})
        stg = await ok("register_environment", api_id=api, name="staging", base_url="https://staging.shop.test")
        assert dev["is_active"] and not stg["is_active"]
        assert "s3cr3t" not in str(dev)
        d = await ok("switch_environment", api_id=api, environment_id=stg["id"])
        d = await ok("get_api_details", api_id=api)
        assert d["active_environment_name"] == "staging"
        assert d["effective_base_url"] == "https://staging.shop.test"
        assert {e["name"]: e["is_active"] for e in d["environments"]} == {"dev": False, "staging": True}
        assert "s3cr3t" not in str(d)
        listed = (await ok("list_apis"))["result"]
        assert [x["name"] for x in listed] == ["blog", "shop"]

        await bad("register_api", name="shop", base_url="https://x.test")
        await bad("register_api", name=" ", base_url="https://x.test")
        await bad("register_api", name="y", base_url="ftp://x.test")
        await bad("register_api", name="y", base_url="https://u:p@x.test")
        await bad("register_environment", api_id=api, name="dev", base_url="http://localhost:1")
        await bad("register_environment", api_id=api, name="qa", base_url="http://localhost:1", variables={"bad key": "v"})
        await bad("switch_environment", api_id=b["id"], environment_id=dev["id"])
        await bad("get_api_details", api_id=str(uuid.uuid4()))
        await bad("get_api_details", api_id="nope")

        db = sqlite3.connect(f"{ROOT}/app.db")
        stored = db.execute("select value_encrypted from environment_variables").fetchone()[0]
        assert "s3cr3t" not in stored
        key = open(f"{ROOT}/.secret.key", "rb").read()
        assert Fernet(key).decrypt(stored).decode() == "s3cr3t-value"
        print("key file mode:", oct(stat.S_IMODE(os.stat(f"{ROOT}/.secret.key").st_mode)))

        gone = await ok("unregister_api", api_id=api)
        assert gone["environments_removed"] == 2
        for t in ("environments", "environment_variables"):
            assert db.execute(f"select count(*) from {t}").fetchone()[0] == 0, t
        assert [x["name"] for x in (await ok("list_apis"))["result"]] == ["blog"]
    print("ALL PASSED")


def test_management():
    asyncio.run(main())
