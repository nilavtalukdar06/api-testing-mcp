"""Group an execution's step results by test case."""

from __future__ import annotations

import uuid
from dataclasses import dataclass

from sqlalchemy.orm import Session

from ...models import StepResult, TestCase
from ..runs.results import step_results


@dataclass
class CaseEvidence:
    case: TestCase
    results: list[StepResult]
    """In step order."""

    @property
    def status(self) -> str:
        if any(r.status == "failed" for r in self.results):
            return "failed"
        return "passed" if len(self.results) == len(self.case.steps) else "incomplete"

    @property
    def failure(self) -> StepResult | None:
        return next((r for r in self.results if r.status == "failed"), None)

    @property
    def duration_ms(self) -> int:
        return sum(r.duration_ms or 0 for r in self.results)


def case_evidence(session: Session, execution_id: uuid.UUID) -> list[CaseEvidence]:
    grouped: dict[uuid.UUID, list[StepResult]] = {}
    for result in step_results(session, execution_id):
        grouped.setdefault(result.test_case_id, []).append(result)
    evidence = [
        CaseEvidence(
            results[0].test_case, sorted(results, key=lambda r: r.test_step.step_order)
        )
        for results in grouped.values()
    ]
    return sorted(evidence, key=lambda e: e.case.execution_order)


def endpoint_label(result: StepResult) -> str | None:
    endpoint = result.test_step.endpoint
    return f"{endpoint.method} {endpoint.path}" if endpoint else None
