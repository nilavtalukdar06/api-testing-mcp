"""Classify failed steps by their most probable cause."""

from __future__ import annotations

import uuid
from dataclasses import dataclass

from fastmcp.exceptions import ToolError
from sqlalchemy import select
from sqlalchemy.orm import Session

from ...models import StepResult, TestCase, TestExecution
from ...schemas import (
    AssertionDetail,
    FailedCaseRef,
    FailureAnalysis,
    FailureCategory,
    FailureDetails,
    HistoryEntry,
    StepDetail,
)
from ..runs.results import get_execution
from .evidence import CaseEvidence, case_evidence, endpoint_label

SEVERITY_ORDER = {"critical": 0, "high": 1, "medium": 2, "low": 3}
HISTORY_LENGTH = 10
MAX_CASES_PER_CATEGORY = 20


@dataclass(frozen=True)
class Cause:
    severity: str
    likely_api_defect: bool
    explanation: str
    next_step: str


CAUSES = {
    "security_gap": Cause(
        "critical", True,
        "A request that should have been refused or sanitised was accepted.",
        "Check the authentication and ownership checks in this endpoint's handler.",
    ),
    "server_error": Cause(
        "high", True,
        "The API returned a 5xx, usually an unhandled exception.",
        "Look for this request in the server logs and handle the input or error.",
    ),
    "validation_gap": Cause(
        "medium", True,
        "Invalid input was accepted.",
        "Add validation for the field named in the test case, or correct the "
        "spec if the value is meant to be allowed.",
    ),
    "response_mismatch": Cause(
        "medium", True,
        "The status was as expected but the response content was not.",
        "Compare the handler's response with the spec and the failed assertions.",
    ),
    "unexpected_status": Cause(
        "medium", True,
        "The API answered with a status the test did not expect.",
        "Decide whether the handler or the test's expected status is wrong.",
    ),
    "rejected_request": Cause(
        "medium", False,
        "A request meant to be valid was refused as invalid. The generated "
        "values may break a rule the spec does not declare.",
        "Read the response body; fix the test data, or the spec if it is missing "
        "the rule.",
    ),
    "not_found": Cause(
        "medium", False,
        "The resource or route was not found, often because a variable holds an "
        "ID that does not exist or the base URL is wrong.",
        "Check the URL, the ID variables and the environment's base_url.",
    ),
    "authentication": Cause(
        "high", False,
        "The API refused the credentials for a request that should succeed.",
        "Check configure_auth and that any token variable is current.",
    ),
    "timeout": Cause(
        "high", True,
        "The API did not answer in time.",
        "Check for slow queries or blocking calls, or raise the step's timeout_ms.",
    ),
    "extraction_failed": Cause(
        "medium", False,
        "A value needed by a later step was not where the test looked.",
        "Fix the step's extract expression to match the response.",
    ),
    "missing_variable": Cause(
        "low", False,
        "The test uses a variable that is not set, so nothing was sent.",
        "Set it with set_request_variables and run again.",
    ),
    "unreachable": Cause(
        "low", False,
        "No connection could be made to the API.",
        "Start the API, or check the environment's base_url.",
    ),
    "request_error": Cause(
        "low", False,
        "The request could not be completed.",
        "Read the error message and check the test case and configuration.",
    ),
}


def classify(test_type: str, result: StepResult) -> str:
    error = result.error_message or ""
    status = result.actual_status_code
    if status is None:
        if "Unknown variable" in error:
            return "missing_variable"
        if "ConnectError" in error or "ConnectTimeout" in error:
            return "unreachable"
        if "Timeout" in error:
            return "timeout"
        return "request_error"

    expected: set[int] = set()
    for check in result.assertion_results:
        if check.assertion.field == "status":
            value = check.expected_value
            values = value if isinstance(value, list) else [value]
            if check.assertion.operator in ("equals", "in"):
                expected.update(v for v in values if isinstance(v, int))
    failed = [c for c in result.assertion_results if c.status == "failed"]

    if status >= 500:
        return "server_error"
    if test_type == "security" and status < 400 and failed:
        return "security_gap"
    if expected and status not in expected:
        if status < 400 and all(code >= 400 for code in expected):
            return "validation_gap"
        if status in (401, 403):
            return "authentication"
        if status == 404:
            return "not_found"
        if status in (400, 422):
            return "rejected_request"
        return "unexpected_status"
    if failed:
        return "response_mismatch"
    if "could not extract" in error:
        return "extraction_failed"
    # A step without assertions fails on any status from 400 up.
    return {401: "authentication", 403: "authentication", 404: "not_found"}.get(
        status, "unexpected_status"
    )


def evidence_text(result: StepResult) -> str:
    """One line saying what went wrong."""
    parts = [
        f"{c.assertion.field} {c.assertion.operator} {c.expected_value!r}, got "
        f"{c.actual_value!r}"
        + (f" ({c.error_message})" if c.error_message else "")
        for c in result.assertion_results
        if c.status == "failed"
    ]
    if result.error_message:
        parts.append(result.error_message)
    return "; ".join(parts)[:300]


def analyze(session: Session, execution_id: uuid.UUID) -> FailureAnalysis:
    execution = get_execution(session, execution_id)
    grouped: dict[str, list[FailedCaseRef]] = {}
    for evidence in case_evidence(session, execution_id):
        result = evidence.failure
        if result is None:
            continue
        grouped.setdefault(classify(evidence.case.test_type, result), []).append(
            FailedCaseRef(
                test_case_id=evidence.case.id,
                name=evidence.case.name,
                endpoint=endpoint_label(result),
                status_code=result.actual_status_code,
                evidence=evidence_text(result),
            )
        )

    categories = [
        FailureCategory(
            category=name,
            severity=CAUSES[name].severity,
            likely_api_defect=CAUSES[name].likely_api_defect,
            count=len(cases),
            explanation=CAUSES[name].explanation,
            next_step=CAUSES[name].next_step,
            cases=cases[:MAX_CASES_PER_CATEGORY],
        )
        for name, cases in grouped.items()
    ]
    categories.sort(
        key=lambda c: (not c.likely_api_defect, SEVERITY_ORDER[c.severity], -c.count)
    )
    defects = sum(c.count for c in categories if c.likely_api_defect)
    total_failed = sum(c.count for c in categories)
    if execution.status in ("pending", "running"):
        summary = f"Still running; {total_failed} failures so far."
    elif not total_failed:
        summary = "No failed test cases."
    else:
        summary = (
            f"{total_failed} failed: {defects} look like API defects, "
            f"{total_failed - defects} like test setup problems."
        )
    return FailureAnalysis(
        execution_id=execution.id,
        status=execution.status,
        total=execution.total_tests,
        passed=execution.passed_tests,
        failed=execution.failed_tests,
        not_run=execution.total_tests - execution.passed_tests - execution.failed_tests,
        summary=summary,
        categories=categories,
    )


def _step_detail(result: StepResult) -> StepDetail:
    return StepDetail(
        name=result.test_step.name,
        status=result.status,
        status_code=result.actual_status_code,
        duration_ms=result.duration_ms,
        error=result.error_message,
        request=result.request_data,
        response=result.response_data,
        assertions=[
            AssertionDetail(
                field=c.assertion.field,
                operator=c.assertion.operator,
                expected=c.expected_value,
                actual=c.actual_value,
                passed=c.status == "passed",
                message=c.error_message,
            )
            for c in result.assertion_results
        ],
    )


def failure_details(session: Session, test_case_id: uuid.UUID) -> FailureDetails:
    case = session.get(TestCase, test_case_id)
    if case is None:
        raise ToolError(f"No test case with id {test_case_id}")

    executions = session.scalars(
        select(TestExecution)
        .where(
            TestExecution.id.in_(
                select(StepResult.execution_id).where(
                    StepResult.test_case_id == test_case_id
                )
            )
        )
        .order_by(TestExecution.started_at.desc())
    ).all()

    history: list[HistoryEntry] = []
    latest_failure: tuple[TestExecution, CaseEvidence] | None = None
    for execution in executions:
        evidence = next(
            e for e in case_evidence(session, execution.id) if e.case.id == case.id
        )
        history.append(
            HistoryEntry(
                execution_id=execution.id,
                status=evidence.status,
                started_at=execution.started_at,
            )
        )
        if latest_failure is None and evidence.failure:
            latest_failure = execution, evidence
        if len(history) >= HISTORY_LENGTH and latest_failure:
            break
    if latest_failure is None:
        raise ToolError(f"Test case {case.name!r} has no recorded failure")

    execution, evidence = latest_failure
    category = classify(case.test_type, evidence.failure)
    cause = CAUSES[category]
    return FailureDetails(
        test_case_id=case.id,
        name=case.name,
        test_type=case.test_type,
        priority=case.priority,
        description=case.description,
        latest_status=history[0].status,
        execution_id=execution.id,
        category=category,
        likely_api_defect=cause.likely_api_defect,
        explanation=cause.explanation,
        next_step=cause.next_step,
        steps=[_step_detail(r) for r in evidence.results],
        history=history[:HISTORY_LENGTH],
    )
