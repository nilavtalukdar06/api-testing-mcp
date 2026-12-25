"""Run test cases on a background thread.

The execution's status in the database is the stop signal, so it also works
for a run started by another server process.
"""

from __future__ import annotations

import logging
import threading
import uuid
from datetime import UTC, datetime

from sqlalchemy import select, update

from ...db import get_session
from ...models import TestExecution
from .plan import PlannedCase
from .step import record_skipped, run_step

logger = logging.getLogger(__name__)
_threads: dict[uuid.UUID, threading.Thread] = {}


def utc_now() -> datetime:
    return datetime.now(UTC).replace(tzinfo=None)


def change_status(
    execution_id: uuid.UUID, allowed: tuple[str, ...], status: str, **values
) -> bool:
    """Atomically move to `status`, only from one of the `allowed` statuses."""
    with get_session() as session:
        changed = session.execute(
            update(TestExecution)
            .where(TestExecution.id == execution_id, TestExecution.status.in_(allowed))
            .values(status=status, **values)
        )
        return changed.rowcount == 1


def _is_running(execution_id: uuid.UUID) -> bool:
    with get_session() as session:
        status = session.scalar(
            select(TestExecution.status).where(TestExecution.id == execution_id)
        )
    return status == "running"


def _count(execution_id: uuid.UUID, passed: bool) -> None:
    column = TestExecution.passed_tests if passed else TestExecution.failed_tests
    with get_session() as session:
        session.execute(
            update(TestExecution)
            .where(TestExecution.id == execution_id)
            .values({column: column + 1})
        )


def _run(
    execution_id: uuid.UUID,
    api_id: uuid.UUID,
    environment_id: uuid.UUID,
    cases: list[PlannedCase],
) -> None:
    for case in cases:
        # Each case starts clean, so results do not depend on their order.
        variables: dict[str, str] = {}
        passed = True
        for step in case.steps:
            if not _is_running(execution_id):
                return
            if passed:
                passed = run_step(
                    execution_id, case.id, step, api_id, environment_id, variables
                )
            else:
                record_skipped(execution_id, case.id, step)
        _count(execution_id, passed)


def _execute(execution_id: uuid.UUID, *args) -> None:
    try:
        if change_status(execution_id, ("pending",), "running", started_at=utc_now()):
            _run(execution_id, *args)
            change_status(execution_id, ("running",), "completed", completed_at=utc_now())
    except Exception:
        logger.exception("Test execution %s broke off", execution_id)
        change_status(execution_id, ("pending", "running"), "failed", completed_at=utc_now())
    finally:
        _threads.pop(execution_id, None)


def start(
    execution_id: uuid.UUID,
    api_id: uuid.UUID,
    environment_id: uuid.UUID,
    cases: list[PlannedCase],
    wait_seconds: float,
) -> None:
    """Start the run and wait up to `wait_seconds` for it to finish."""
    thread = threading.Thread(
        target=_execute,
        args=(execution_id, api_id, environment_id, cases),
        daemon=True,
    )
    _threads[execution_id] = thread
    thread.start()
    thread.join(wait_seconds)


def stop(execution_id: uuid.UUID, wait_seconds: float = 5.0) -> bool:
    """Cancel a run. Returns False if it had already finished."""
    stopped = change_status(
        execution_id, ("pending", "running"), "cancelled", completed_at=utc_now()
    )
    if stopped and (thread := _threads.get(execution_id)):
        thread.join(wait_seconds)  # Let a request already in flight be recorded.
    return stopped
