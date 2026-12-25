"""Pass/fail statistics for an execution."""

from __future__ import annotations

import math
import uuid
from collections import Counter
from collections.abc import Iterable

from sqlalchemy.orm import Session

from ...schemas import Counts, ResponseTimes, SlowRequest, TestSummary
from ..analysis.evidence import case_evidence
from ..analysis.regressions import stored_regressions
from ..runs.results import get_execution

SLOWEST = 5


def _counts(statuses: Iterable[str], total: int | None = None) -> Counts:
    """Anything neither passed nor failed counts as skipped."""
    found = Counter(statuses)
    total = sum(found.values()) if total is None else total
    return Counts(
        total=total,
        passed=found["passed"],
        failed=found["failed"],
        skipped=total - found["passed"] - found["failed"],
    )


def summarize(session: Session, execution_id: uuid.UUID) -> TestSummary:
    execution = get_execution(session, execution_id)
    cases = case_evidence(session, execution_id)
    results = [(e.case, r) for e in cases for r in e.results]
    timed = sorted(
        ((r.duration_ms, case, r) for case, r in results if r.duration_ms is not None),
        key=lambda item: item[0],
        reverse=True,
    )

    def grouped(attribute: str) -> dict[str, Counts]:
        groups: dict[str, list[str]] = {}
        for evidence in cases:
            if evidence.case.phase != "test":
                continue
            groups.setdefault(getattr(evidence.case, attribute), []).append(evidence.status)
        return {name: _counts(statuses) for name, statuses in groups.items()}

    finished = execution.passed_tests + execution.failed_tests
    times = None
    if timed:
        ascending = [duration for duration, _, _ in reversed(timed)]
        times = ResponseTimes(
            average_ms=round(sum(ascending) / len(ascending)),
            p95_ms=ascending[math.ceil(len(ascending) * 0.95) - 1],
            max_ms=ascending[-1],
        )
    elapsed = None
    if execution.started_at and execution.completed_at:
        elapsed = round(
            (execution.completed_at - execution.started_at).total_seconds() * 1000
        )

    return TestSummary(
        execution_id=execution.id,
        suite_name=execution.suite.name,
        environment=execution.environment.name,
        status=execution.status,
        test_cases=Counts(
            total=execution.total_tests,
            passed=execution.passed_tests,
            failed=execution.failed_tests,
            skipped=execution.total_tests - finished,
        ),
        pass_rate=round(100 * execution.passed_tests / finished, 1) if finished else 0.0,
        steps=_counts(r.status for _, r in results),
        assertions=_counts(a.status for _, r in results for a in r.assertion_results),
        by_test_type=grouped("test_type"),
        by_priority=grouped("priority"),
        duration_ms=elapsed,
        response_times=times,
        slowest_requests=[
            SlowRequest(test_case=case.name, step=r.test_step.name, duration_ms=duration)
            for duration, case, r in timed[:SLOWEST]
        ],
        regressions=dict(
            Counter(r.severity for r in stored_regressions(session, execution.id))
        ),
        started_at=execution.started_at,
        completed_at=execution.completed_at,
    )
