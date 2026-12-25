"""Write generated files next to the database."""

from __future__ import annotations

import uuid
from pathlib import Path

from sqlalchemy import select
from sqlalchemy.orm import Session

from ...db import DB_PATH
from ...models import ExecutionArtifact

REPORTS_DIR = DB_PATH.parent / "reports"
MAX_RETURNED = 20_000


def write_file(filename: str, content: str) -> dict:
    """Returns the fields of an `ExportedFile`."""
    REPORTS_DIR.mkdir(exist_ok=True)
    path = REPORTS_DIR / filename
    path.write_text(content, encoding="utf-8")
    return {
        "path": str(path),
        "content": content[:MAX_RETURNED],
        "content_truncated": len(content) > MAX_RETURNED,
    }


def record_artifact(
    session: Session,
    execution_id: uuid.UUID,
    artifact_type: str,
    path: str | Path,
) -> None:
    """Note a file made from an execution, once per type and path."""
    existing = session.scalar(
        select(ExecutionArtifact).where(
            ExecutionArtifact.execution_id == execution_id,
            ExecutionArtifact.artifact_type == artifact_type,
            ExecutionArtifact.storage_path == str(path),
        )
    )
    if existing is None:
        session.add(
            ExecutionArtifact(
                execution_id=execution_id,
                artifact_type=artifact_type,
                storage_path=str(path),
            )
        )
