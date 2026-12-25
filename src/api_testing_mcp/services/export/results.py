"""Export an execution's full results as JSON or JUnit XML."""

from __future__ import annotations

import json
import uuid

from sqlalchemy.orm import Session

from ...schemas import ResultsExport
from ..analysis.evidence import case_evidence
from ..analysis.failures import step_detail
from ..analysis.reports import junit_xml
from ..runs.results import get_execution
from .files import record_artifact, write_file


def export_results(
    session: Session, execution_id: uuid.UUID, export_format: str
) -> ResultsExport:
    execution = get_execution(session, execution_id)
    cases = case_evidence(session, execution_id)
    if export_format == "junit":
        # The same file generate_test_report writes: the content is identical.
        filename, content = f"{execution.id}.xml", junit_xml(execution, cases)
    else:
        filename = f"{execution.id}.results.json"
        content = json.dumps(
            {
                "execution_id": str(execution.id),
                "suite": execution.suite.name,
                "environment": execution.environment.name,
                "status": execution.status,
                "total": execution.total_tests,
                "passed": execution.passed_tests,
                "failed": execution.failed_tests,
                "started_at": execution.started_at and execution.started_at.isoformat(),
                "completed_at": execution.completed_at
                and execution.completed_at.isoformat(),
                "test_cases": [
                    {
                        "test_case_id": str(e.case.id),
                        "name": e.case.name,
                        "test_type": e.case.test_type,
                        "priority": e.case.priority,
                        "status": e.status,
                        "duration_ms": e.duration_ms,
                        "steps": [
                            step_detail(r).model_dump(mode="json") for r in e.results
                        ],
                    }
                    for e in cases
                ],
            },
            indent=2,
        )

    written = write_file(filename, content)
    record_artifact(session, execution.id, export_format, written["path"])
    return ResultsExport(execution_id=execution.id, format=export_format, **written)
