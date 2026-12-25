"""Assemble the results of an execution."""

from __future__ import annotations

import uuid
from typing import Any

from fastmcp.exceptions import ToolError
from sqlalchemy import select
from sqlalchemy.orm import Session, selectinload

from ...models import AssertionResult, StepResult, TestCase, TestExecution
from ...schemas import AssertionFailure, CaseResult, StepOutcome, TestRunResult
from .step import shorten

BODY_PREVIEW = 500
PHASES = ("setup", "test", "cleanup")


def get_execution(session: Session, execution_id: uuid.UUID) -> TestExecution:
    execution = session.get(TestExecution, execution_id)
    if execution is None:
        raise ToolError(f"No test execution with id {execution_id}")
    return execution


def step_results(session: Session, execution_id: uuid.UUID) -> list[StepResult]:
    return list(
        session.scalars(
            select(StepResult)
            .where(StepResult.execution_id == execution_id)
            .options(
                selectinload(StepResult.test_case).selectinload(TestCase.steps),
                selectinload(StepResult.test_step),
                selectinload(StepResult.assertion_results).selectinload(
                    AssertionResult.assertion
                ),
            )
        )
    )


def case_status(results: list[StepResult]) -> str:
    if any(r.status == "failed" for r in results):
        return "failed"
    # A finished run is complete even if the case has gained steps since.
    finished = results[0].execution.status == "completed"
    enough = len(results) >= len(results[0].test_case.steps)
    return "passed" if finished or enough else "incomplete"


def describe_run(session: Session, execution_id: uuid.UUID) -> TestRunResult:
    execution = get_execution(session, execution_id)
    by_case: dict[uuid.UUID, list[StepResult]] = {}
    for result in step_results(session, execution_id):
        by_case.setdefault(result.test_case_id, []).append(result)

    cases = []
    for results in by_case.values():
        results.sort(key=lambda r: r.test_step.step_order)
        case = results[0].test_case
        status = case_status(results)
        cases.append(
            (
                (
                    status == "passed",
                    PHASES.index(case.phase),
                    case.execution_order,
                ),
                CaseResult(
                    test_case_id=case.id,
                    name=case.name,
                    test_type=case.test_type,
                    priority=case.priority,
                    phase=case.phase,
                    status=status,
                    steps=[] if status == "passed" else [_step(r) for r in results],
                ),
            )
        )

    return TestRunResult(
        execution_id=execution.id,
        suite_id=execution.suite_id,
        suite_name=execution.suite.name,
        environment=execution.environment.name,
        status=execution.status,
        total=execution.total_tests,
        passed=execution.passed_tests,
        failed=execution.failed_tests,
        not_run=execution.total_tests - execution.passed_tests - execution.failed_tests,
        started_at=execution.started_at,
        completed_at=execution.completed_at,
        test_cases=[case for _, case in sorted(cases, key=lambda pair: pair[0])],
    )


def _step(result: StepResult) -> StepOutcome:
    request: dict[str, Any] = result.request_data or {}
    response: dict[str, Any] = result.response_data or {}
    failed = result.status == "failed"

    def preview(body: Any) -> Any:
        return shorten(body, BODY_PREVIEW) if failed and body is not None else None

    return StepOutcome(
        name=result.test_step.name,
        status=result.status,
        method=request.get("method"),
        url=request.get("url"),
        status_code=result.actual_status_code,
        duration_ms=result.duration_ms,
        error=result.error_message,
        failed_assertions=[
            AssertionFailure(
                field=a.assertion.field,
                operator=a.assertion.operator,
                expected=a.expected_value,
                actual=a.actual_value,
                message=a.error_message,
            )
            for a in result.assertion_results
            if a.status == "failed"
        ],
        request_body=preview(request.get("body")),
        response_body=preview(response.get("body")),
    )
