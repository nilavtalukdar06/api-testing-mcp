"""Create executions for suites, single cases and reruns."""

from __future__ import annotations

import uuid
from dataclasses import dataclass

from fastmcp.exceptions import ToolError
from sqlalchemy.orm import Session

from ...models import Environment, TestCase, TestExecution, TestSuite
from ..environments import ensure_active_environment
from .plan import RunPlan, plan_case
from .results import get_execution, step_results


@dataclass(frozen=True)
class Run:
    execution_id: uuid.UUID
    api_id: uuid.UUID
    environment_id: uuid.UUID
    plan: RunPlan


def _create(
    session: Session,
    suite: TestSuite,
    cases: list[TestCase],
    environment_id: uuid.UUID | None,
) -> Run:
    api = suite.api
    if environment_id is None:
        environment = ensure_active_environment(session, api)
    else:
        environment = session.get(Environment, environment_id)
        if environment is None or environment.api_id != api.id:
            raise ToolError(f"API {api.name!r} has no environment with id {environment_id}")

    execution = TestExecution(
        suite=suite,
        environment=environment,
        trigger_source="mcp",
        total_tests=len(cases),
    )
    session.add(execution)
    session.flush()

    def phase(name: str) -> list:
        chosen = {case.id for case in cases}
        return [
            plan_case(c)
            for c in suite.test_cases
            if c.phase == name and c.is_enabled and c.id not in chosen
        ]

    plan = RunPlan(phase("setup"), [plan_case(c) for c in cases], phase("cleanup"))
    return Run(execution.id, api.id, environment.id, plan)


def plan_suite_run(
    session: Session, suite_id: uuid.UUID, environment_id: uuid.UUID | None
) -> Run:
    suite = session.get(TestSuite, suite_id)
    if suite is None:
        raise ToolError(f"No test suite with id {suite_id}")
    cases = [case for case in suite.test_cases if case.is_enabled and case.phase == "test"]
    if not cases:
        raise ToolError(f"Suite {suite.name!r} has no enabled test cases")
    return _create(session, suite, cases, environment_id)


def plan_case_run(session: Session, test_case_id: uuid.UUID) -> Run:
    case = session.get(TestCase, test_case_id)
    if case is None:
        raise ToolError(
            f"No test case with id {test_case_id}; list_test_suites shows the IDs"
        )
    return _create(session, case.suite, [case], None)


def plan_rerun(session: Session, execution_id: uuid.UUID) -> Run:
    """The failed cases of an execution, on the same environment."""
    execution = get_execution(session, execution_id)
    if execution.status in ("pending", "running"):
        raise ToolError("That execution is still running; wait for it or stop it")
    failed = {
        r.test_case_id: r.test_case
        for r in step_results(session, execution_id)
        if r.status == "failed" and r.test_case.phase == "test"
    }
    if execution.status == "failed" and not failed:
        raise ToolError("Setup failed, so no test ran; run the suite again")
    if not failed:
        raise ToolError("That execution has no failed test cases")
    cases = sorted(failed.values(), key=lambda c: c.execution_order)
    return _create(session, execution.suite, cases, execution.environment_id)
