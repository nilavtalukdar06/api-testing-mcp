"""Persist and list test suites."""

from __future__ import annotations

import uuid
from collections import Counter
from typing import Any

from fastmcp.exceptions import ToolError
from sqlalchemy import select
from sqlalchemy.orm import Session, selectinload

from ..models import (
    Api,
    Assertion,
    Endpoint,
    TestCase,
    TestExecution,
    TestStep,
    TestSuite,
)
from ..schemas import (
    AssertionSpec,
    BaselineSummary,
    Deleted,
    RequestTemplate,
    StepSpec,
    TestCaseDetails,
    TestCaseSpec,
    TestCaseSummary,
    TestSuiteSummary,
)
from .apis import get_api
from .generation.drafts import required_variables
from .validation import require_name


def get_suite(session: Session, suite_id: uuid.UUID) -> TestSuite:
    suite = session.get(TestSuite, suite_id)
    if suite is None:
        raise ToolError(f"No test suite with id {suite_id}")
    return suite


def get_case(session: Session, test_case_id: uuid.UUID) -> TestCase:
    case = session.get(TestCase, test_case_id)
    if case is None:
        raise ToolError(
            f"No test case with id {test_case_id}; list_test_suites shows the IDs"
        )
    return case


def _require_idle(session: Session, suite: TestSuite) -> None:
    """Results of a run in progress refer to the rows about to change."""
    running = session.scalar(
        select(TestExecution.id).where(
            TestExecution.suite_id == suite.id,
            TestExecution.status.in_(("pending", "running")),
        )
    )
    if running:
        raise ToolError(
            f"Execution {running} of this suite is still running; wait for it, or "
            "use stop_test_execution"
        )


def _check_endpoints(session: Session, api: Api, steps: list[StepSpec]) -> None:
    for endpoint_id in {step.endpoint_id for step in steps if step.endpoint_id}:
        endpoint = session.get(Endpoint, endpoint_id)
        if endpoint is None or endpoint.api_spec.api_id != api.id:
            raise ToolError(f"API {api.name!r} has no endpoint with id {endpoint_id}")


def _set_steps(case: TestCase, specs: list[StepSpec]) -> None:
    """Make the case's steps match `specs`.

    Steps are updated by position and unchanged assertions are kept, because
    deleting either also deletes the past results that refer to it.
    """
    for step in case.steps[len(specs) :]:
        for assertion in [a for a in case.assertions if a.test_step is step]:
            case.assertions.remove(assertion)
        case.steps.remove(step)

    for number, spec in enumerate(specs):
        if number < len(case.steps):
            step = case.steps[number]
        else:
            step = TestStep(step_order=number)
            case.steps.append(step)
        step.name = spec.name
        step.endpoint_id = spec.endpoint_id
        step.request_config = spec.request.model_dump(mode="json")
        step.extract_variables = spec.extract or None
        step.timeout_ms = spec.timeout_ms

        wanted = list(spec.assertions)
        for assertion in [a for a in case.assertions if a.test_step is step]:
            same = AssertionSpec(
                field=assertion.field,
                operator=assertion.operator,
                expected=assertion.expected_value,
            )
            # Compared as JSON, where true and 1 differ.
            match = next(
                (w for w in wanted if w.model_dump_json() == same.model_dump_json()),
                None,
            )
            if match is None:
                case.assertions.remove(assertion)
            else:
                wanted.remove(match)
        for assertion in wanted:
            case.assertions.append(
                Assertion(
                    test_step=step,
                    field=assertion.field,
                    operator=assertion.operator,
                    expected_value=assertion.expected,
                )
            )

    endpoint_ids = {spec.endpoint_id for spec in specs}
    # Workflows span endpoints, so only their steps record one.
    case.endpoint_id = endpoint_ids.pop() if len(endpoint_ids) == 1 else None


def _add_cases(session: Session, suite: TestSuite, cases: list[TestCaseSpec]) -> None:
    if any(case.api_id != suite.api.id for case in cases):
        raise ToolError("All test cases in a suite must belong to the same API")
    _check_endpoints(session, suite.api, [step for case in cases for step in case.steps])
    first = max((case.execution_order for case in suite.test_cases), default=-1) + 1
    for order, spec in enumerate(cases, start=first):
        case = TestCase(
            name=spec.name,
            description=spec.description,
            test_type=spec.test_type,
            priority=spec.priority,
            phase=spec.phase,
            is_enabled=True,
            execution_order=order,
        )
        _set_steps(case, spec.steps)
        suite.test_cases.append(case)
    session.flush()


def save_test_suite(
    session: Session, name: str, cases: list[TestCaseSpec]
) -> TestSuiteSummary:
    name = require_name(name)
    api = get_api(session, cases[0].api_id)
    if any(suite.name == name for suite in api.test_suites):
        raise ToolError(f"API {api.name!r} already has a test suite named {name!r}")
    suite = TestSuite(api=api, name=name)
    session.add(suite)
    _add_cases(session, suite, cases)
    return _summarize(suite)


def add_test_cases(
    session: Session, suite_id: uuid.UUID, cases: list[TestCaseSpec]
) -> TestSuiteSummary:
    suite = get_suite(session, suite_id)
    _add_cases(session, suite, cases)
    return _summarize(suite)


def delete_test_suite(session: Session, suite_id: uuid.UUID) -> Deleted:
    suite = get_suite(session, suite_id)
    _require_idle(session, suite)
    deleted = Deleted(
        id=suite.id,
        name=suite.name,
        also_deleted={
            "test_cases": len(suite.test_cases),
            "test_executions": len(suite.executions),
            "baselines": len(suite.baselines),
        },
    )
    session.delete(suite)
    session.flush()
    return deleted


def describe_case(case: TestCase) -> TestCaseDetails:
    steps = [
        StepSpec(
            name=step.name,
            endpoint_id=step.endpoint_id,
            request=RequestTemplate(**step.request_config),
            extract=step.extract_variables or {},
            timeout_ms=step.timeout_ms,
            assertions=[
                AssertionSpec(
                    field=a.field, operator=a.operator, expected=a.expected_value
                )
                for a in case.assertions
                if a.test_step_id == step.id
            ],
        )
        for step in case.steps
    ]
    details = TestCaseDetails(
        test_case_id=case.id,
        suite_id=case.suite_id,
        api_id=case.suite.api_id,
        name=case.name,
        description=case.description,
        test_type=case.test_type,
        priority=case.priority,
        phase=case.phase,
        is_enabled=case.is_enabled,
        steps=steps,
        requires_variables=[],
    )
    provided = {
        name
        for other in case.suite.test_cases
        if other.phase == "setup" and other.is_enabled and other is not case
        for step in other.steps
        for name in step.extract_variables or {}
    }
    details.requires_variables = [
        name for name in required_variables(details) if name not in provided
    ]
    return details


def update_test_case(
    session: Session,
    test_case_id: uuid.UUID,
    changes: dict[str, Any],
    steps: list[StepSpec] | None,
) -> TestCaseDetails:
    """`changes` holds plain columns; None means leave as it is."""
    case = get_case(session, test_case_id)
    changes = {key: value for key, value in changes.items() if value is not None}
    if not changes and steps is None:
        raise ToolError("Nothing to change was given")
    if "name" in changes:
        changes["name"] = require_name(changes["name"])
    for key, value in changes.items():
        setattr(case, key, value)
    if steps is not None:
        _require_idle(session, case.suite)
        _check_endpoints(session, case.suite.api, steps)
        _set_steps(case, steps)
    session.flush()
    return describe_case(case)


def list_test_suites(session: Session, api_id: uuid.UUID) -> list[TestSuiteSummary]:
    get_api(session, api_id)
    suites = session.scalars(
        select(TestSuite)
        .where(TestSuite.api_id == api_id)
        .options(selectinload(TestSuite.test_cases).selectinload(TestCase.steps))
        .order_by(TestSuite.name)
    )
    return [_summarize(suite) for suite in suites]


def _summarize(suite: TestSuite) -> TestSuiteSummary:
    return TestSuiteSummary(
        suite_id=suite.id,
        api_id=suite.api_id,
        name=suite.name,
        description=suite.description,
        test_case_count=len(suite.test_cases),
        step_count=sum(len(case.steps) for case in suite.test_cases),
        test_types=dict(Counter(case.test_type for case in suite.test_cases)),
        test_cases=[
            TestCaseSummary(
                test_case_id=case.id,
                name=case.name,
                test_type=case.test_type,
                priority=case.priority,
                phase=case.phase,
                is_enabled=case.is_enabled,
                step_count=len(case.steps),
            )
            for case in suite.test_cases
        ],
        baselines=[
            BaselineSummary(
                baseline_id=baseline.id,
                name=baseline.name,
                execution_id=baseline.execution_id,
                created_at=baseline.created_at,
            )
            for baseline in sorted(suite.baselines, key=lambda b: b.created_at)
        ],
        created_at=suite.created_at,
    )
