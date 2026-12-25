"""A snapshot of the test cases to run, independent of any database session."""

from __future__ import annotations

import uuid
from dataclasses import dataclass
from typing import Any

from ...models import TestCase


@dataclass(frozen=True)
class PlannedAssertion:
    id: uuid.UUID
    field: str
    operator: str
    expected: Any


@dataclass(frozen=True)
class PlannedStep:
    id: uuid.UUID
    request: dict[str, Any]
    extract: dict[str, str]
    timeout_ms: int | None
    assertions: list[PlannedAssertion]


@dataclass(frozen=True)
class PlannedCase:
    id: uuid.UUID
    steps: list[PlannedStep]


@dataclass(frozen=True)
class RunPlan:
    setup: list[PlannedCase]
    tests: list[PlannedCase]
    cleanup: list[PlannedCase]


def plan_case(case: TestCase) -> PlannedCase:
    steps = []
    for number, step in enumerate(case.steps, start=1):
        is_last = number == len(case.steps)
        steps.append(
            PlannedStep(
                id=step.id,
                request=dict(step.request_config),
                extract=dict(step.extract_variables or {}),
                timeout_ms=step.timeout_ms,
                assertions=[
                    PlannedAssertion(a.id, a.field, a.operator, a.expected_value)
                    for a in case.assertions
                    # Assertions not tied to a step check the final response.
                    if a.test_step_id == step.id or (a.test_step_id is None and is_last)
                ],
            )
        )
    return PlannedCase(case.id, steps)
