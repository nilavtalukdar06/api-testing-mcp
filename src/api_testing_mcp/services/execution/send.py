"""Put prepared requests on the network. Nothing here touches the database."""

from __future__ import annotations

import time
from dataclasses import dataclass, field

import httpx2

from .auth import fetch_oauth2_token
from .prepare import PreparedRequest

TIMEOUT_SECONDS = 30.0
MAX_BODY_BYTES = 1024 * 1024


@dataclass
class Outcome:
    status_code: int | None = None
    headers: dict[str, str] = field(default_factory=dict)
    cookies: dict[str, str] = field(default_factory=dict)
    body: str = ""
    truncated: bool = False
    duration_ms: int | None = None
    error: str | None = None


def send_request(
    prepared: PreparedRequest, timeout: float = TIMEOUT_SECONDS
) -> Outcome:
    """Send once. Redirects are returned, not followed, so that credentials
    are never forwarded to another server."""
    outcome = Outcome()
    started = None
    try:
        if prepared.oauth2 is not None:
            token = fetch_oauth2_token(prepared.oauth2, timeout)
            prepared.headers["Authorization"] = f"Bearer {token}"
            prepared.secrets.add(token)

        started = time.perf_counter()
        with (
            httpx2.Client(timeout=timeout, follow_redirects=False) as client,
            client.stream(
                prepared.method,
                prepared.url,
                headers=prepared.headers,
                content=prepared.content,
            ) as response,
        ):
            outcome.status_code = response.status_code
            outcome.headers = dict(response.headers)
            outcome.cookies = {c.name: c.value or "" for c in response.cookies.jar}
            body = bytearray()
            for chunk in response.iter_bytes():
                body.extend(chunk)
                # The client timeout is per read; this bounds endless streams.
                if len(body) > MAX_BODY_BYTES or (
                    time.perf_counter() - started > timeout
                ):
                    outcome.truncated = True
                    break
            outcome.body = _decode(bytes(body[:MAX_BODY_BYTES]), response)
    except (httpx2.HTTPError, httpx2.InvalidURL, ValueError) as error:
        outcome.error = f"{type(error).__name__}: {error}"
    if started is not None:
        outcome.duration_ms = round((time.perf_counter() - started) * 1000)
    return outcome


def _decode(body: bytes, response: httpx2.Response) -> str:
    try:
        text = body.decode(response.charset_encoding or "utf-8", errors="replace")
    except LookupError:  # The server named an unknown charset.
        text = body.decode("utf-8", errors="replace")
    if "\x00" in text:
        content_type = response.headers.get("content-type", "unknown type")
        return f"<binary body: {len(body)} bytes, {content_type}>"
    return text
