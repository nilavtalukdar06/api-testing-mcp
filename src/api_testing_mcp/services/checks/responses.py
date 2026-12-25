"""Load a stored response for checking."""

from __future__ import annotations

import json
import uuid
from dataclasses import dataclass
from typing import Any

from fastmcp.exceptions import ToolError
from sqlalchemy.orm import Session

from ...models import Environment, RequestExecution, TestExecution
from ..execution.records import current_secrets, get_execution, load_payload
from ..execution.redaction import redact
from ..execution.send import Outcome

MAX_SHOWN = 500


@dataclass
class StoredResponse:
    execution: RequestExecution
    outcome: Outcome
    secrets: set[str]

    def show(self, value: Any) -> Any:
        """A response value made safe and small enough to return."""
        value = redact(value, self.secrets)
        text = value if isinstance(value, str) else json.dumps(value)
        return value if len(text) <= MAX_SHOWN else f"{text[:MAX_SHOWN]}... (truncated)"

    def require_json(self) -> Any:
        if self.outcome.truncated:
            raise ToolError("The stored response body was truncated")
        return json.loads(self.outcome.body)


def load_response(session: Session, execution_id: uuid.UUID) -> StoredResponse:
    if session.get(TestExecution, execution_id) is not None:
        raise ToolError(
            "That is a test run. These tools check single requests: use the "
            "execution_id returned by execute_request"
        )
    execution = get_execution(session, execution_id)
    if execution.status_code is None:
        raise ToolError(f"That request got no response: {execution.error_message}")

    payload = load_payload(execution)
    response = payload["response"]
    environment = (
        session.get(Environment, execution.environment_id)
        if execution.environment_id
        else None
    )
    return StoredResponse(
        execution=execution,
        outcome=Outcome(
            status_code=execution.status_code,
            headers=response["headers"],
            cookies=response["cookies"],
            body=response["body"],
            truncated=response["truncated"],
            duration_ms=execution.duration_ms,
        ),
        secrets=set(payload["secrets"]) | current_secrets(session, environment),
    )
