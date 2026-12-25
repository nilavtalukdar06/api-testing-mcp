"""Export a test suite as a Postman Collection v2.1."""

from __future__ import annotations

import json
import re
import uuid
from typing import Any
from urllib.parse import quote, urlencode

from fastmcp.exceptions import ToolError
from sqlalchemy.orm import Session

from ...models import Environment, TestSuite
from ...schemas import PostmanExport
from ..runs.results import PHASES
from ..execution.auth import (
    ApiKeyCredentials,
    BasicCredentials,
    BearerCredentials,
    find_profile,
    load_credentials,
)
from ..execution.prepare import environment_variables
from ..execution.records import current_secrets
from ..execution.redaction import redact
from ..execution.templating import PLACEHOLDER
from ..runs.plan import plan_case
from .files import write_file
from .postman_scripts import test_script

SCHEMA = "https://schema.getpostman.com/json/collection/v2.1.0/collection.json"


def _plain(value: Any) -> Any:
    """Postman has no `|json` suffix or spaces inside placeholders."""
    if isinstance(value, str):
        return PLACEHOLDER.sub(lambda m: f"{{{{{m[1]}}}}}", value)
    if isinstance(value, dict):
        return {_plain(k): _plain(v) for k, v in value.items()}
    if isinstance(value, list):
        return [_plain(item) for item in value]
    return value


# Postman inserts variable values as they are, while the runner escapes them for
# query strings, forms and JSON. A pre-request script prepares escaped copies,
# named `<variable>__url` or `<variable>__json`.
TYPED = r"\{\{\s*([A-Za-z_][A-Za-z0-9_.-]*)\s*\|\s*json\s*\}\}"
ESCAPE_SCRIPT = """\
for (const [name, kind] of %s) {
    const value = pm.variables.get(name);
    if (value !== undefined) pm.variables.set(name + '__' + kind, kind === 'url'
        ? encodeURIComponent(value) : JSON.stringify(String(value)).slice(1, -1));
}"""


def _escaped(value: Any, kind: str, used: set[tuple[str, str]]) -> Any:
    """Point every placeholder inside `value` at its escaped copy."""
    if isinstance(value, str):
        if kind == "json" and re.fullmatch(TYPED, value):
            return value  # Inserted bare, so it needs no escaping.

        def rename(match: re.Match[str]) -> str:
            used.add((match[1], kind))
            return f"{{{{{match[1]}__{kind}}}}}"

        return PLACEHOLDER.sub(rename, value)
    if isinstance(value, dict):
        return {k: _escaped(v, kind, used) for k, v in value.items()}
    if isinstance(value, list):
        return [_escaped(item, kind, used) for item in value]
    return value


def _json_body(body: Any, used: set[tuple[str, str]]) -> str:
    text = json.dumps(_escaped(body, "json", used), indent=2, ensure_ascii=False)
    # A quoted "{{name|json}}" becomes a bare {{name}}, keeping its type.
    return _plain(re.sub(f'"{TYPED}"', r"{{\1}}", text))


def _encode(value: Any) -> str:
    text = str(value).lower() if isinstance(value, bool) else str(value)
    return quote(text, safe="{}|:,/@!$'()*;.-_~")


def _url(path: str, params: dict[str, Any], used: set[tuple[str, str]]) -> str:
    url = _plain(path)
    if "://" not in url:
        url = "{{base_url}}/" + url.lstrip("/")
    pairs = [
        f"{_encode(name)}={_encode(_escaped(item, 'url', used))}"
        for name, value in params.items()
        for item in (value if isinstance(value, list) else [value])
        if item is not None
    ]
    if pairs:
        url += ("&" if "?" in url else "?") + "&".join(pairs)
    return url


def _item(name: str, request: dict[str, Any], script: list[str], auth_key: tuple) -> dict:
    headers = _plain(dict(request.get("headers") or {}))
    params = request.get("params") or {}
    body = request.get("body")
    lowered = {key.lower() for key in headers}
    used: set[tuple[str, str]] = set()
    payload: dict[str, Any] = {"method": request["method"].upper(), "header": []}

    if body is not None:
        content_type = next(
            (v for k, v in headers.items() if k.lower() == "content-type"), ""
        )
        if isinstance(body, str):
            payload["body"] = {"mode": "raw", "raw": _plain(body)}
        elif "x-www-form-urlencoded" in content_type.lower():
            form = urlencode(_escaped(body, "url", used), doseq=True, safe="{}")
            payload["body"] = {"mode": "raw", "raw": form}
        else:
            payload["body"] = {
                "mode": "raw",
                "raw": _json_body(body, used),
                "options": {"raw": {"language": "json"}},
            }
            if not content_type:
                headers["Content-Type"] = "application/json"

    payload["header"] = [{"key": k, "value": v} for k, v in headers.items()]
    payload["url"] = _url(request["url"], params, used)

    # The collection's auth must not override what this request sets itself.
    kind, key_name = auth_key
    provides_own = (
        "authorization" in lowered
        if kind != "apikey"
        else key_name.lower() in lowered or key_name in params
    )
    if not request.get("use_auth", True) or provides_own:
        payload["auth"] = {"type": "noauth"}

    events = [("test", script)]
    if used:
        prepare = ESCAPE_SCRIPT % json.dumps(sorted(used))
        events.insert(0, ("prerequest", prepare.split("\n")))
    return {
        "name": name,
        "request": payload,
        "event": [
            {"listen": listen, "script": {"type": "text/javascript", "exec": lines}}
            for listen, lines in events
        ],
        "protocolProfileBehavior": {"followRedirects": False, "disableBodyPruning": True},
    }


def _auth(session: Session, environment: Environment | None, notes: list[str]):
    """(collection auth, (type, key name)). Literal secrets become variables."""
    profile = environment and find_profile(session, environment)
    if not profile:
        return None, (None, "")
    credentials = load_credentials(profile)

    def reference(value: str, variable: str) -> str:
        return _plain(value) if PLACEHOLDER.search(value) else f"{{{{{variable}}}}}"

    def entries(**values: str) -> list[dict]:
        return [{"key": k, "value": v, "type": "string"} for k, v in values.items()]

    if isinstance(credentials, ApiKeyCredentials):
        auth = {
            "type": "apikey",
            "apikey": entries(
                key=credentials.name,
                value=reference(credentials.key, "api_key"),
                **{"in": credentials.location},
            ),
        }
        return auth, ("apikey", credentials.name)
    if isinstance(credentials, BasicCredentials):
        auth = {
            "type": "basic",
            "basic": entries(
                username=reference(credentials.username, "auth_username"),
                password=reference(credentials.password, "auth_password"),
            ),
        }
        return auth, ("basic", "")
    if isinstance(credentials, BearerCredentials):
        token = reference(credentials.token, "auth_token")
        if credentials.prefix != "Bearer":
            value = f"{credentials.prefix} {token}".strip()
            auth = {
                "type": "apikey",
                "apikey": entries(key="Authorization", value=value, **{"in": "header"}),
            }
            return auth, ("bearer", "")
    else:
        token = "{{oauth_access_token}}"
        notes.append(
            "OAuth2 token fetching is not exported; set oauth_access_token yourself"
        )
    return {"type": "bearer", "bearer": entries(token=token)}, ("bearer", "")


def export_collection(session: Session, suite_id: uuid.UUID) -> PostmanExport:
    suite = session.get(TestSuite, suite_id)
    if suite is None:
        raise ToolError(f"No test suite with id {suite_id}")
    api = suite.api
    environment = api.default_environment
    notes: list[str] = []
    auth, auth_key = _auth(session, environment, notes)

    folders, extracted = [], set()
    ordered = sorted(suite.test_cases, key=lambda c: PHASES.index(c.phase))
    for case in ordered:
        if not case.is_enabled:
            continue
        planned = plan_case(case)
        items = []
        for step, record in zip(planned.steps, case.steps):
            assertions = [a for a in case.assertions if a.id in {p.id for p in step.assertions}]
            script = test_script(assertions, step.extract)
            items.append(_item(record.name, step.request, script, auth_key))
            extracted |= set(step.extract)
        folders.append({"name": case.name, "description": case.description or "", "item": items})
    if not folders:
        raise ToolError(f"Suite {suite.name!r} has no enabled test cases")

    collection: dict[str, Any] = {
        "info": {
            "name": suite.name,
            "description": f"Test suite for {api.name}",
            "schema": SCHEMA,
        },
        "item": folders,
    }
    if auth:
        collection["auth"] = auth

    # Mask anything secret that was typed into a test case or assertion.
    secrets: set[str] = set()
    for each in api.environments:
        secrets |= current_secrets(session, each)
    collection = redact(collection, secrets)

    # Declare every variable used, with values only for non-secret ones.
    values: dict[str, str] = {}
    secret_names: set[str] = set()
    if environment:
        values, _ = environment_variables(environment)
        secret_names = {v.key for v in environment.variables if v.is_secret}
    used = dict.fromkeys(
        re.sub(r"__(url|json)$", "", name)
        for name, _ in PLACEHOLDER.findall(json.dumps(collection))
    )
    used.pop("base_url", None)
    base_url = environment.base_url if environment else api.base_url
    collection["variable"] = [{"key": "base_url", "value": base_url}] + [
        {"key": name, "value": "" if name in secret_names else values.get(name, "")}
        for name in used
    ]
    if any(len(folder["item"]) > 1 for folder in folders):
        notes.append("Postman runs later steps of a case even after one fails")

    slug = re.sub(r"[^a-z0-9]+", "-", suite.name.lower()).strip("-")[:50] or "suite"
    written = write_file(
        f"{slug}-{str(suite.id)[:8]}.postman_collection.json",
        json.dumps(collection, indent=2, ensure_ascii=False),
    )
    return PostmanExport(
        suite_id=suite.id,
        request_count=sum(len(folder["item"]) for folder in folders),
        variables_to_set=[
            v["key"]
            for v in collection["variable"]
            if v["value"] == "" and v["key"] not in extracted
        ],
        notes=notes,
        **written,
    )
