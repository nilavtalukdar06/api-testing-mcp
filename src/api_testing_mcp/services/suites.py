"""Persist and list test suites."""

from __future__ import annotations

import uuid
from collections import Counter

from fastmcp.exceptions import ToolError
from sqlalchemy import select
from sqlalchemy.orm import Session, selectinload

from ..models import Assertion, Endpoint, TestCase, TestStep, TestSuite
from ..schemas import (
    BaselineSummary,
    TestCaseSpec,
    TestCaseSummary,
    TestSuiteSummary,
)
from .apis import get_api
from .validation import require_name


def save_test_suite(
    session: Session, name: str, cases: list[TestCaseSpec]
) -> TestSuiteSummary:
    name = require_name(name)
    api_ids = {case.api_id for case in cases}
    if len(api_ids) != 1:
        raise ToolError("All test cases in a suite must belong to the same API")
    api = get_api(session, api_ids.pop())
    if any(suite.name == name for suite in api.test_suites):
        raise ToolError(f"API {api.name!r} already has a test suite named {name!r}")

    for endpoint_id in {s.endpoint_id for c in cases for s in c.steps if s.endpoint_id}:
        endpoint = session.get(Endpoint, endpoint_id)
        if endpoint is None or endpoint.api_spec.api_id != api.id:
            raise ToolError(f"API {api.name!r} has no endpoint with id {endpoint_id}")

    suite = TestSuite(api=api, name=name)
    for order, spec in enumerate(cases):
        endpoint_ids = {step.endpoint_id for step in spec.steps}
        case = TestCase(
            # Workflows span endpoints, so only their steps record one.
            endpoint_id=endpoint_ids.pop() if len(endpoint_ids) == 1 else None,
            name=spec.name,
            description=spec.description,
            test_type=spec.test_type,
            priority=spec.priority,
            execution_order=order,
        )
        for number, step_spec in enumerate(spec.steps):
            step = TestStep(
                endpoint_id=step_spec.endpoint_id,
                step_order=number,
                name=step_spec.name,
                request_config=step_spec.request.model_dump(mode="json"),
                extract_variables=step_spec.extract or None,
                timeout_ms=step_spec.timeout_ms,
            )
            case.steps.append(step)
            for assertion in step_spec.assertions:
                case.assertions.append(
                    Assertion(
                        test_step=step,
                        field=assertion.field,
                        operator=assertion.operator,
                        expected_value=assertion.expected,
                    )
                )
        suite.test_cases.append(case)
    session.add(suite)
    session.flush()
    return _summarize(suite)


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
