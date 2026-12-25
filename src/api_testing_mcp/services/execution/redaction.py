"""Keep known secret values out of stored requests and tool output."""

from __future__ import annotations

import json
from collections.abc import Iterable
from typing import Any
from urllib.parse import quote, quote_plus

MASK = "***"
# Masking very short values would blank out unrelated text such as IDs.
MIN_SECRET_LENGTH = 6
SENSITIVE_HEADERS = {"authorization", "proxy-authorization", "cookie", "x-api-key"}


def redact(value: Any, secrets: Iterable[str]) -> Any:
    forms = {
        form
        for secret in secrets
        if len(secret) >= MIN_SECRET_LENGTH
        for form in (secret, quote(secret, safe=""), quote_plus(secret), json.dumps(secret)[1:-1])
    }
    # Longest first, so a secret containing another is masked whole.
    ordered = sorted(forms, key=len, reverse=True)

    def walk(node: Any) -> Any:
        if isinstance(node, str):
            for form in ordered:
                node = node.replace(form, MASK)
            return node
        if isinstance(node, dict):
            return {k: walk(v) for k, v in node.items()}
        if isinstance(node, list):
            return [walk(item) for item in node]
        return node

    return walk(value)


def mask_headers(headers: dict[str, str], extra: Iterable[str] = ()) -> dict[str, str]:
    sensitive = SENSITIVE_HEADERS | {name.lower() for name in extra}
    return {k: MASK if k.lower() in sensitive else v for k, v in headers.items()}
