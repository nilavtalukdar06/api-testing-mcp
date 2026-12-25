"""Baselines of passing results, and what differs from them later."""

from __future__ import annotations

import hashlib
import json
import uuid
from typing import Any

from fastmcp.exceptions import ToolError
from sqlalchemy import delete, select
from sqlalchemy.orm import Session

from ...models import (
    BaselineResult,
    RegressionResult,
    TestBaseline,
    TestExecution,
    TestSuite,
)
from ...schemas import BaselineCreated, Deleted, Regression, RegressionReport
from ..runs.results import get_execution
from ..validation import require_name
from .evidence import CaseEvidence, case_evidence
from .failures import SEVERITY_ORDER, evidence_text

TRUNCATED_SUFFIX = "... (truncated)"


def _finished(execution: TestExecution) -> None:
    if execution.status in ("pending", "running"):
        raise ToolError("That execution is still running; wait for it or stop it")


def create_baseline(
    session: Session,
    suite_id: uuid.UUID,
    execution_id: uuid.UUID,
    name: str | None = None,
) -> BaselineCreated:
    suite = session.get(TestSuite, suite_id)
    if suite is None:
        raise ToolError(f"No test suite with id {suite_id}")
    execution = get_execution(session, execution_id)
    if execution.suite_id != suite.id:
        raise ToolError("That execution is not a run of this suite")
    _finished(execution)

    baseline = TestBaseline(suite=suite, execution=execution, name="")
    excluded = []
    for evidence in case_evidence(session, execution_id):
        if evidence.case.phase != "test":
            continue
        if evidence.status != "passed":
            excluded.append(evidence.case.name)
            continue
        steps = [
            {
                "step_id": str(r.test_step_id),
                "status_code": r.actual_status_code,
                "body": (r.response_data or {}).get("body"),
            }
            for r in evidence.results
        ]
        baseline.results.append(
            BaselineResult(
                test_case=evidence.case,
                response_hash=hashlib.sha256(
                    json.dumps(steps, sort_keys=True).encode()
                ).hexdigest(),
                status_code=evidence.results[-1].actual_status_code,
                response_snapshot={"steps": steps},
            )
        )
    if not baseline.results:
        raise ToolError("No test case passed in that execution, so there is nothing to keep")

    if name is None:
        started = execution.started_at or execution.created_at
        name = f"{suite.name} {started:%Y-%m-%d %H:%M:%S}"
    baseline.name = require_name(name)
    session.add(baseline)
    session.flush()
    return BaselineCreated(
        baseline_id=baseline.id,
        name=baseline.name,
        suite_id=suite.id,
        execution_id=execution.id,
        created_at=baseline.created_at,
        case_count=len(baseline.results),
        excluded=excluded,
    )


def delete_baseline(session: Session, baseline_id: uuid.UUID) -> Deleted:
    baseline = session.get(TestBaseline, baseline_id)
    if baseline is None:
        raise ToolError(f"No baseline with id {baseline_id}")
    deleted = Deleted(
        id=baseline.id, name=baseline.name, also_deleted={"results": len(baseline.results)}
    )
    session.delete(baseline)
    session.flush()
    return deleted


def _kind(value: Any) -> str:
    if value is None:
        return "null"
    if isinstance(value, bool):
        return "boolean"
    if isinstance(value, (int, float)):
        return "number"
    return {dict: "object", list: "array"}.get(type(value), "string")


def shape_changes(before: Any, after: Any, path: str = "body") -> list[tuple[str, str]]:
    """(change, description) for fields that appeared, vanished or changed
    type. Values are ignored, and so is null standing in for another type."""
    old, new = _kind(before), _kind(after)
    if "null" in (old, new):
        return []
    if old != new:
        return [("changed", f"{path} was {old}, now {new}")]
    changes: list[tuple[str, str]] = []
    if old == "object":
        for key in dict.fromkeys([*before, *after]):
            if key not in after:
                changes.append(("removed", f"{path}.{key} was removed"))
            elif key not in before:
                changes.append(("added", f"{path}.{key} was added"))
            else:
                changes += shape_changes(before[key], after[key], f"{path}.{key}")
    elif old == "array" and before and after:
        changes = shape_changes(_merge(before), _merge(after), f"{path}[]")
    return changes


def _merge(items: list[Any]) -> Any:
    """One example standing for all array items, with every field seen."""
    if all(isinstance(item, dict) for item in items):
        merged: dict[str, Any] = {}
        for item in items:
            for key, value in item.items():
                if merged.get(key) is None:
                    merged[key] = value
        return merged
    return next((item for item in items if item is not None), None)


def _cut_off(body: Any) -> bool:
    return isinstance(body, str) and body.endswith(TRUNCATED_SUFFIX)


def _compare_case(
    stored: BaselineResult, evidence: CaseEvidence, notes: list[str]
) -> list[Regression]:
    case = evidence.case
    current = {str(r.test_step_id): r for r in evidence.results}
    found: list[Regression] = []

    def add(result, kind: str, severity: str, detail: str, expected: dict, actual: dict) -> None:
        found.append(
            Regression(
                test_case_id=case.id,
                name=case.name,
                step=result.test_step.name,
                type=kind,
                severity=severity,
                detail=detail,
                expected=expected,
                actual=actual,
            )
        )

    for step in stored.response_snapshot["steps"]:
        result = current.get(step["step_id"])
        if result is None or result.status == "skipped":
            continue
        before, after = step["status_code"], result.actual_status_code
        body_before = step["body"]
        body_after = (result.response_data or {}).get("body")

        if before != after:
            if (after or 0) >= 500 or (case.test_type == "security" and (after or 500) < 400):
                severity = "critical"
            elif before < 400:
                severity = "high"
            else:
                severity = "medium"
            add(result, "status_change", severity,
                f"Status was {before}, now {after or 'no response'}",
                {"status_code": before},
                {"status_code": after, "error": result.error_message})
            # A different status brings a different body; not a second finding.
            continue

        if _cut_off(body_before) or _cut_off(body_after):
            notes.append(f"{case.name}: body too large to compare its structure")
        elif changes := shape_changes(body_before, body_after):
            breaking = any(change != "added" for change, _ in changes)
            add(result, "schema_change", "high" if breaking else "low",
                "; ".join(text for _, text in changes[:10]),
                {"body": body_before}, {"body": body_after})

        if result.status == "failed" and not any(r.step == result.test_step.name for r in found):
            add(result, "behavior_change", case.priority,
                f"Passed in the baseline, now fails: {evidence_text(result)}",
                {"status": "passed"}, {"status": "failed"})
    return found


def detect_regressions(
    session: Session, execution_id: uuid.UUID, baseline_id: uuid.UUID
) -> RegressionReport:
    execution = get_execution(session, execution_id)
    _finished(execution)
    baseline = session.get(TestBaseline, baseline_id)
    if baseline is None:
        raise ToolError(f"No baseline with id {baseline_id}")
    if baseline.suite_id != execution.suite_id:
        raise ToolError("The baseline and the execution belong to different suites")

    evidence = {e.case.id: e for e in case_evidence(session, execution_id)}
    regressions: list[Regression] = []
    not_compared, notes = [], []
    compared = 0
    if baseline.execution.environment_id != execution.environment_id:
        notes.append(
            f"The baseline ran on {baseline.execution.environment.name!r} and this "
            f"run on {execution.environment.name!r}; some differences may be expected"
        )
    for stored in baseline.results:
        current = evidence.get(stored.test_case_id)
        if current is None:
            not_compared.append(stored.test_case.name)
            continue
        compared += 1
        regressions += _compare_case(stored, current, notes)
    regressions.sort(key=lambda r: (SEVERITY_ORDER[r.severity], r.name))

    # Replace any earlier comparison of the same pair.
    session.execute(
        delete(RegressionResult).where(
            RegressionResult.execution_id == execution.id,
            RegressionResult.baseline_id == baseline.id,
        )
    )
    session.add_all(
        RegressionResult(
            execution_id=execution.id,
            baseline_id=baseline.id,
            test_case_id=r.test_case_id,
            regression_type=r.type,
            severity=r.severity,
            expected_data=r.expected,
            actual_data={**r.actual, "step": r.step, "detail": r.detail},
        )
        for r in regressions
    )
    return RegressionReport(
        baseline_id=baseline.id,
        execution_id=execution.id,
        regressed=bool(regressions),
        compared_cases=compared,
        regressed_cases=len({r.test_case_id for r in regressions}),
        regressions=regressions,
        not_compared=not_compared,
        notes=notes,
    )


def stored_regressions(session: Session, execution_id: uuid.UUID) -> list[RegressionResult]:
    found = session.scalars(
        select(RegressionResult).where(RegressionResult.execution_id == execution_id)
    )
    return sorted(found, key=lambda r: SEVERITY_ORDER[r.severity])
