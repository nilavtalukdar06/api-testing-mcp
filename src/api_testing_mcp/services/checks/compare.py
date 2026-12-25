"""Structural differences between two responses."""

from __future__ import annotations

import json
import re
from collections.abc import Iterator
from typing import Any

from ...schemas import ComparisonResult, Difference
from .json_schema import body_location
from .responses import StoredResponse

MAX_DIFFERENCES = 50
# These change between otherwise identical responses.
VOLATILE_HEADERS = {
    "age", "cf-ray", "connection", "content-length", "date", "etag", "keep-alive",
    "server-timing", "set-cookie", "traceparent", "transfer-encoding",
    "x-correlation-id", "x-request-id", "x-response-time", "x-runtime",
}
_ABSENT = object()


def _kind(value: Any) -> str:
    if isinstance(value, bool):
        return "boolean"
    if isinstance(value, (int, float)):
        return "number"
    return type(value).__name__


def _walk(before: Any, after: Any, path: tuple) -> Iterator[tuple[tuple, str, Any, Any]]:
    """Yield (path, change, before, after)."""
    if before is _ABSENT:
        yield path, "added", None, after
    elif after is _ABSENT:
        yield path, "removed", before, None
    elif _kind(before) != _kind(after):
        yield path, "type_changed", before, after
    elif isinstance(before, dict):
        for key in dict.fromkeys([*before, *after]):
            yield from _walk(
                before.get(key, _ABSENT), after.get(key, _ABSENT), (*path, key)
            )
    elif isinstance(before, list):
        for index in range(max(len(before), len(after))):
            yield from _walk(
                before[index] if index < len(before) else _ABSENT,
                after[index] if index < len(after) else _ABSENT,
                (*path, index),
            )
    elif before != after:
        yield path, "changed", before, after


def _ignored(location: str, ignore: set[str]) -> bool:
    """A path covers everything under it; `[*]` stands for any index."""
    for candidate in (location, re.sub(r"\[\d+\]", "[*]", location)):
        for prefix in ignore:
            if candidate == prefix or candidate.startswith((f"{prefix}.", f"{prefix}[")):
                return True
    return False


def _parse(text: str) -> Any:
    try:
        return json.loads(text)
    except ValueError:
        return text


def compare(
    first: StoredResponse, second: StoredResponse, ignore: list[str]
) -> ComparisonResult:
    ignored = set(ignore)

    def difference(location: str, change: str, before: Any, after: Any) -> Difference:
        # Mask with the secrets of the response each value came from.
        return Difference(
            path=location,
            change=change,
            before=second.show(first.show(before)),
            after=first.show(second.show(after)),
        )

    def headers_of(response: StoredResponse) -> dict[str, str]:
        return {
            k.lower(): v
            for k, v in response.outcome.headers.items()
            if k.lower() not in VOLATILE_HEADERS
        }

    headers = [
        difference(f"headers.{path[0]}", change, before, after)
        for path, change, before, after in _walk(
            headers_of(first), headers_of(second), ()
        )
        if not _ignored(f"headers.{path[0]}", {i.lower() for i in ignored})
    ]
    body = [
        (body_location(path), change, before, after)
        for path, change, before, after in _walk(
            _parse(first.outcome.body), _parse(second.outcome.body), ()
        )
    ]
    body = [item for item in body if not _ignored(item[0], ignored)]

    codes = [first.outcome.status_code, second.outcome.status_code]
    status_same = codes[0] == codes[1] or "status" in ignored
    return ComparisonResult(
        identical=status_same and not headers and not body,
        status_codes=codes,
        duration_ms=[first.outcome.duration_ms, second.outcome.duration_ms],
        header_differences=headers,
        body_differences=[difference(*item) for item in body[:MAX_DIFFERENCES]],
        body_difference_count=len(body),
        truncated_bodies=first.outcome.truncated or second.outcome.truncated,
    )
