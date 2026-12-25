"""Run test cases on a background thread.

The execution's status in the database is the stop signal, so it also works
for a run started by another server process.
"""

from __future__ import annotations

import logging
import os
import threading
import uuid
from datetime import UTC, datetime

from sqlalchemy import select, update

from ...db import DATA_DIR, get_session
from ...models import TestExecution
from .plan import PlannedCase, RunPlan
from .step import record_skipped, run_step

try:
    import fcntl
except ImportError:  # Windows
    fcntl = None

logger = logging.getLogger(__name__)
_threads: dict[uuid.UUID, threading.Thread] = {}


def cancel_abandoned_runs() -> None:
    """Cancel runs whose server exited before they finished.

    Every server holds a shared lock until it exits, so getting an exclusive one
    proves that no other server is alive to be working on a run.
    """
    if fcntl is None:
        return
    # Left open on purpose: the lock lasts as long as the process.
    lock = os.open(DATA_DIR / ".server.lock", os.O_RDWR | os.O_CREAT, 0o600)
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        pass
    else:
        with get_session() as session:
            session.execute(
                update(TestExecution)
                .where(TestExecution.status.in_(("pending", "running")))
                .values(status="cancelled", completed_at=utc_now())
            )
    fcntl.flock(lock, fcntl.LOCK_SH)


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
    plan: RunPlan,
) -> bool:
    """Returns False if a setup case failed, in which case no test was run."""

    def run_case(
        case: PlannedCase, variables: dict[str, str], *, even_if_stopped: bool = False
    ) -> bool | None:
        """Whether the case passed, or None if the run was stopped."""
        passed = True
        for step in case.steps:
            if not even_if_stopped and not _is_running(execution_id):
                return None
            if passed:
                passed = run_step(
                    execution_id, case.id, step, api_id, environment_id, variables
                )
            else:
                record_skipped(execution_id, case.id, step)
        return passed

    shared: dict[str, str] = {}
    extracted: dict[str, str] = {}

    def run_tests() -> bool:
        for case in plan.setup:
            if not (passed := run_case(case, shared)):
                return passed is None
        for case in plan.tests:
            # Each test starts from the setup's values only, so results do not
            # depend on the order of the tests.
            variables = dict(shared)
            passed = run_case(case, variables)
            extracted.update(variables)
            if passed is None:
                return True
            _count(execution_id, passed)
        return True

    try:
        return run_tests()
    finally:
        # Also after a failure or a stop, or test data would be left behind.
        for case in plan.cleanup:
            run_case(case, {**extracted, **shared}, even_if_stopped=True)


def _execute(execution_id: uuid.UUID, *args) -> None:
    try:
        if change_status(execution_id, ("pending",), "running", started_at=utc_now()):
            status = "completed" if _run(execution_id, *args) else "failed"
            change_status(execution_id, ("running",), status, completed_at=utc_now())
    except Exception:
        logger.exception("Test execution %s broke off", execution_id)
        change_status(execution_id, ("pending", "running"), "failed", completed_at=utc_now())
    finally:
        _threads.pop(execution_id, None)


def start(
    execution_id: uuid.UUID,
    api_id: uuid.UUID,
    environment_id: uuid.UUID,
    plan: RunPlan,
    wait_seconds: float,
) -> None:
    """Start the run and wait up to `wait_seconds` for it to finish."""
    thread = threading.Thread(
        target=_execute,
        args=(execution_id, api_id, environment_id, plan),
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
