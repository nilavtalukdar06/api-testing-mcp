"""Download an OpenAPI/Swagger document and turn it into plain JSON data."""

from __future__ import annotations

import json
import math
from typing import Any
from urllib.parse import urlsplit

import httpx2
import yaml
from fastmcp.exceptions import ToolError

COMMON_SPEC_PATHS = (
    "/openapi.json",
    "/openapi.yaml",
    "/swagger.json",
    "/v3/api-docs",
    "/v2/api-docs",
    "/swagger/v1/swagger.json",
    "/api-docs",
)
MAX_SPEC_BYTES = 20 * 1024 * 1024
MAX_SPEC_NODES = 2_000_000
TIMEOUT_SECONDS = 20.0


class _YamlLoader(getattr(yaml, "CSafeLoader", yaml.SafeLoader)):
    """Safe loader that keeps dates as strings, as JSON would."""


_YamlLoader.yaml_implicit_resolvers = {
    first_char: [
        (tag, pattern)
        for tag, pattern in resolvers
        if tag != "tag:yaml.org,2002:timestamp"
    ]
    for first_char, resolvers in _YamlLoader.yaml_implicit_resolvers.items()
}


def common_spec_urls(base_url: str) -> list[str]:
    """Likely spec locations under the base URL and at the server root."""
    parts = urlsplit(base_url)
    roots = dict.fromkeys([base_url, f"{parts.scheme}://{parts.netloc}"])
    return [f"{root}{path}" for root in roots for path in COMMON_SPEC_PATHS]


def fetch_spec(urls: list[str]) -> tuple[str, dict[str, Any]]:
    """Return the first URL that serves a spec, along with the parsed document."""
    failures: list[str] = []
    with httpx2.Client(follow_redirects=True, timeout=TIMEOUT_SECONDS) as client:
        for url in urls:
            try:
                return url, _parse(_download(client, url))
            except httpx2.ConnectError as error:
                # The server is unreachable, so other paths will fail too.
                raise ToolError(f"Could not connect to {url}: {error}") from error
            except (httpx2.HTTPError, httpx2.InvalidURL, ValueError) as error:
                failures.append(f"{url}: {error}")
    raise ToolError("No OpenAPI/Swagger document found.\n" + "\n".join(failures))


def _download(client: httpx2.Client, url: str) -> bytes:
    headers = {"Accept": "application/json, application/yaml, */*"}
    with client.stream("GET", url, headers=headers) as response:
        if not response.is_success:
            raise ValueError(f"HTTP {response.status_code}")
        body = bytearray()
        for chunk in response.iter_bytes():
            body.extend(chunk)
            if len(body) > MAX_SPEC_BYTES:
                raise ValueError(f"larger than {MAX_SPEC_BYTES} bytes")
    return bytes(body)


def _parse(body: bytes) -> dict[str, Any]:
    try:
        text = body.decode("utf-8-sig")
        try:
            document = json.loads(text)
        except json.JSONDecodeError:
            document = yaml.load(text, Loader=_YamlLoader)
        document = _to_json_data(document, [MAX_SPEC_NODES])
    except (yaml.YAMLError, UnicodeDecodeError, RecursionError) as error:
        raise ValueError(f"not valid JSON or YAML ({type(error).__name__})") from error

    if not isinstance(document, dict) or not (
        str(document.get("openapi", "")).startswith("3.")
        or str(document.get("swagger", "")) == "2.0"
    ):
        raise ValueError("not an OpenAPI 3.x or Swagger 2.0 document")
    if not isinstance(document.get("paths", {}), dict):
        raise ValueError("'paths' must be an object")
    return document


def _to_json_data(node: Any, budget: list[int]) -> Any:
    """Coerce parsed YAML to JSON types: string keys, no special values.

    The node budget stops YAML alias bombs from expanding without limit.
    """
    budget[0] -= 1
    if budget[0] < 0:
        raise ValueError("document is too large")
    if isinstance(node, dict):
        return {str(key): _to_json_data(value, budget) for key, value in node.items()}
    if isinstance(node, list):
        return [_to_json_data(item, budget) for item in node]
    if isinstance(node, float) and not math.isfinite(node):
        return str(node)
    if node is None or isinstance(node, (str, int, float, bool)):
        return node
    return str(node)
