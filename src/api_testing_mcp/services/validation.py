from __future__ import annotations

from urllib.parse import urlsplit

from fastmcp.exceptions import ToolError


def require_name(value: str) -> str:
    name = value.strip()
    if not name:
        raise ToolError("name must not be empty")
    return name


def require_http_url(value: str, field: str) -> str:
    url = value.strip()
    try:
        parts = urlsplit(url)
        parts.port  # raises ValueError on a malformed port
    except ValueError as error:
        raise ToolError(f"{field} is not a valid URL: {error}") from error
    if parts.scheme not in ("http", "https") or not parts.hostname:
        raise ToolError(f"{field} must be an absolute http(s) URL")
    if parts.username or parts.password:
        raise ToolError(
            f"{field} must not contain credentials; "
            "store them as environment variables instead"
        )
    return url


def require_base_url(value: str) -> str:
    url = require_http_url(value, "base_url")
    if "?" in url or "#" in url:
        raise ToolError("base_url must not contain a query string or fragment")
    return url.rstrip("/")
