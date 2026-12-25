"""Store discovered specs and report what changed between versions.

Fetching happens outside these functions so no database session is held open
during network calls.
"""

from __future__ import annotations

import hashlib
import json
import uuid
from datetime import UTC, datetime
from typing import Any

from fastmcp.exceptions import ToolError
from sqlalchemy import select
from sqlalchemy.orm import Session

from ..db import get_session
from ..models import ApiSpec, Endpoint
from ..schemas import DiscoveryResult, EndpointChanges, RequestSpec
from .apis import get_api
from .execution.auth import fetch_oauth2_token, find_profile
from .execution.prepare import prepare_request
from .openapi import extract_operations, operation_signature
from .spec_fetcher import TIMEOUT_SECONDS, common_spec_urls
from .validation import require_http_url


def latest_spec(session: Session, api_id: uuid.UUID) -> ApiSpec | None:
    return session.scalar(
        select(ApiSpec)
        .where(ApiSpec.api_id == api_id)
        .order_by(ApiSpec.discovered_at.desc())
        .limit(1)
    )


def require_spec(session: Session, api_id: uuid.UUID) -> ApiSpec:
    api = get_api(session, api_id)
    spec = latest_spec(session, api_id)
    if spec is None:
        raise ToolError(f"No spec discovered for API {api.name!r}; run discover_api")
    return spec


def discovery_urls(
    session: Session, api_id: uuid.UUID, spec_url: str | None
) -> list[str]:
    """The URLs to try: the one given or saved, else common locations."""
    api = get_api(session, api_id)
    if spec_url is not None:
        return [require_http_url(spec_url, "spec_url")]
    if api.spec_url:
        return [api.spec_url]
    active = api.default_environment
    return common_spec_urls(active.base_url if active else api.base_url)


def sign_in(api_id: uuid.UUID, url: str) -> tuple[str, dict[str, str]] | None:
    """The URL and headers carrying the API's configured auth, or None if there
    is none or the URL is not on the active environment's server."""
    with get_session() as session:
        environment = get_api(session, api_id).default_environment
        if environment is None or find_profile(session, environment) is None:
            return None
        try:
            prepared = prepare_request(
                session, RequestSpec(method="GET", url=url, api_id=api_id)
            )
        except ToolError:
            return None
    if prepared.oauth2 is not None:
        token = fetch_oauth2_token(prepared.oauth2, TIMEOUT_SECONDS)
        prepared.headers["Authorization"] = f"Bearer {token}"
    return prepared.url, prepared.headers


def refresh_url(session: Session, api_id: uuid.UUID) -> str:
    spec = require_spec(session, api_id)
    url = get_api(session, api_id).spec_url or spec.source_url
    if url is None:
        raise ToolError("No spec URL saved; run discover_api with spec_url")
    return url


def store_spec(
    session: Session, api_id: uuid.UUID, url: str, document: dict[str, Any]
) -> DiscoveryResult:
    """Save the document as a new spec version, unless nothing has changed.

    Old versions are kept because test cases reference their endpoints.
    """
    api = get_api(session, api_id)
    api.spec_url = url
    content_hash = hashlib.sha256(
        json.dumps(document, sort_keys=True).encode()
    ).hexdigest()
    info = document.get("info")
    info = info if isinstance(info, dict) else {}
    operations = extract_operations(document)

    previous = latest_spec(session, api_id)
    changes = None
    if previous is not None and previous.content_hash == content_hash:
        previous.source_url = url
        spec, changed = previous, False
    else:
        if previous is not None:
            changes = _compare(previous.spec_document, document)
        changed = True
        spec = ApiSpec(
            api=api,
            version=str(info.get("version", "unknown")),
            source_url=url,
            spec_document=document,
            content_hash=content_hash,
            # The column default only has one-second precision, too coarse to
            # order versions by.
            discovered_at=datetime.now(UTC).replace(tzinfo=None),
            endpoints=[
                Endpoint(
                    method=operation.method,
                    path=operation.path,
                    operation_id=operation.operation_id,
                    summary=operation.summary,
                    request_schema=operation.request_schema,
                    response_schema=operation.response_schema,
                    security_scheme=operation.security,
                    tags=operation.tags,
                )
                for operation in operations.values()
            ],
        )
        session.add(spec)
    session.flush()

    fmt = "swagger" if "swagger" in document else "openapi"
    return DiscoveryResult(
        api_id=api_id,
        spec_id=spec.id,
        spec_url=url,
        spec_format=f"{fmt} {document[fmt]}",
        title=str(info["title"]) if "title" in info else None,
        version=spec.version,
        endpoint_count=len(operations),
        changed=changed,
        changes=changes,
    )


def _compare(old: dict[str, Any], new: dict[str, Any]) -> EndpointChanges:
    before = extract_operations(old)
    after = extract_operations(new)

    def labels(keys) -> list[str]:
        return [f"{method} {path}" for method, path in sorted(keys, key=lambda k: k[::-1])]

    return EndpointChanges(
        added=labels(after.keys() - before.keys()),
        removed=labels(before.keys() - after.keys()),
        modified=labels(
            key
            for key in before.keys() & after.keys()
            if operation_signature(old, before[key])
            != operation_signature(new, after[key])
        ),
    )
