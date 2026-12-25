"""Save executions and present them with secrets removed."""

from __future__ import annotations

import json
import uuid
from typing import Any

from fastmcp.exceptions import ToolError
from sqlalchemy.orm import Session

from ...models import Environment, RequestExecution
from ...schemas import ExecutionDetails
from ...security import decrypt_value, encrypt_value
from .auth import find_profile, load_credentials, secret_values
from .prepare import PreparedRequest, environment_variables
from .redaction import mask_headers, redact
from .send import Outcome


def record_execution(
    session: Session, prepared: PreparedRequest, outcome: Outcome
) -> RequestExecution:
    secrets = prepared.secrets
    payload = {
        "request": redact(
            {
                "headers": mask_headers(prepared.headers, prepared.sensitive_headers),
                "body": prepared.body,
            },
            secrets,
        ),
        # Kept unredacted so tokens can be extracted from it later.
        "response": {
            "headers": outcome.headers,
            "cookies": outcome.cookies,
            "body": outcome.body,
            "truncated": outcome.truncated,
        },
        "secrets": sorted(secrets),
    }
    execution = RequestExecution(
        api_id=prepared.api_id,
        environment_id=prepared.environment_id,
        method=prepared.method,
        url=redact(prepared.url, secrets),
        status_code=outcome.status_code,
        duration_ms=outcome.duration_ms,
        error_message=redact(outcome.error, secrets),
        payload_encrypted=encrypt_value(json.dumps(payload)),
    )
    session.add(execution)
    session.flush()
    return execution


def get_execution(session: Session, execution_id: uuid.UUID) -> RequestExecution:
    execution = session.get(RequestExecution, execution_id)
    if execution is None:
        raise ToolError(f"No execution with id {execution_id}")
    return execution


def load_payload(execution: RequestExecution) -> dict[str, Any]:
    return json.loads(decrypt_value(execution.payload_encrypted))


def _current_secrets(session: Session, environment: Environment | None) -> set[str]:
    """Secrets set since the request ran, such as a token extracted from it."""
    if environment is None:
        return set()
    _, secrets = environment_variables(environment)
    if profile := find_profile(session, environment):
        secrets |= secret_values(load_credentials(profile))
    return secrets


def describe_execution(
    session: Session, execution: RequestExecution, body_limit: int | None = None
) -> ExecutionDetails:
    """`body_limit` caps the response body, in characters."""
    payload = load_payload(execution)
    environment = (
        session.get(Environment, execution.environment_id)
        if execution.environment_id
        else None
    )
    secrets = set(payload["secrets"]) | _current_secrets(session, environment)
    request = redact(payload["request"], secrets)
    response = redact(payload["response"], secrets)

    body: Any = response["body"]
    truncated = response["truncated"]
    if body_limit is not None and len(body) > body_limit:
        body, truncated = body[:body_limit], True
    else:
        try:
            body = json.loads(body)
        except ValueError:
            pass

    return ExecutionDetails(
        execution_id=execution.id,
        api_id=execution.api_id,
        environment_id=execution.environment_id,
        environment=environment.name if environment else None,
        method=execution.method,
        url=redact(execution.url, secrets),
        request_headers=request["headers"],
        request_body=request["body"],
        status_code=execution.status_code,
        duration_ms=execution.duration_ms,
        error=redact(execution.error_message, secrets),
        response_headers=response["headers"],
        response_cookies=response["cookies"],
        response_body=body,
        body_truncated=truncated,
        created_at=execution.created_at,
    )
