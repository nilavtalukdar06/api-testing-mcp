"""Write an execution report as Markdown, JUnit XML or JSON."""

from __future__ import annotations

import json
import re
import uuid
from xml.etree import ElementTree

from sqlalchemy import select
from sqlalchemy.orm import Session

from ...db import DB_PATH
from ...models import ExecutionArtifact, TestExecution
from ...schemas import FailureAnalysis, TestReport
from ..runs.results import get_execution
from .evidence import CaseEvidence, case_evidence
from .failures import analyze, evidence_text
from .regressions import stored_regressions

REPORTS_DIR = DB_PATH.parent / "reports"
MAX_RETURNED = 20_000
# format -> (artifact type, file extension)
FORMATS = {"markdown": ("report", "md"), "junit": ("junit", "xml"), "json": ("json", "json")}


def _cell(text: str) -> str:
    return " ".join(str(text).split()).replace("|", "\\|")


def _markdown(
    session: Session,
    execution: TestExecution,
    analysis: FailureAnalysis,
    cases: list[CaseEvidence],
) -> str:
    lines = [
        f"# Test report: {execution.suite.name}",
        "",
        f"- API: {execution.suite.api.name}",
        f"- Environment: {execution.environment.name} ({execution.environment.base_url})",
        f"- Execution: {execution.id}",
        f"- Started: {execution.started_at:%Y-%m-%d %H:%M:%S} UTC"
        if execution.started_at
        else "- Started: not yet",
        f"- Status: {execution.status}",
        "",
        "| Total | Passed | Failed | Not run |",
        "| --- | --- | --- | --- |",
        f"| {analysis.total} | {analysis.passed} | {analysis.failed} | {analysis.not_run} |",
        "",
        analysis.summary,
    ]
    for category in analysis.categories:
        kind = "likely API defect" if category.likely_api_defect else "likely test setup"
        lines += [
            "",
            f"## {category.category.replace('_', ' ').capitalize()} "
            f"({category.count}, {category.severity}, {kind})",
            "",
            f"{category.explanation} {category.next_step}",
            "",
            *(f"- **{case.name}**: {_cell(case.evidence)}" for case in category.cases),
        ]
    if regressions := stored_regressions(session, execution.id):
        lines += ["", "## Regressions", ""]
        lines += [
            f"- **{r.severity}** {r.regression_type.replace('_', ' ')} in "
            f"{r.test_case.name}: {_cell(r.actual_data.get('detail', ''))}"
            for r in regressions
        ]
    lines += ["", "## All cases", "", "| Result | Type | Time (ms) | Case |", "| --- | --- | --- | --- |"]
    lines += [
        f"| {e.status} | {e.case.test_type} | {e.duration_ms} | {_cell(e.case.name)} |"
        for e in cases
    ]
    return "\n".join(lines) + "\n"


def _xml_safe(text: str) -> str:
    return re.sub(r"[^\t\n\r\x20-\ud7ff\ue000-\ufffd\U00010000-\U0010ffff]", "?", text)


def _junit(execution: TestExecution, cases: list[CaseEvidence]) -> str:
    suite = ElementTree.Element(
        "testsuite",
        name=_xml_safe(execution.suite.name),
        tests=str(len(cases)),
        failures=str(sum(e.status == "failed" for e in cases)),
        skipped=str(sum(e.status == "incomplete" for e in cases)),
        time=f"{sum(e.duration_ms for e in cases) / 1000:.3f}",
    )
    for evidence in cases:
        element = ElementTree.SubElement(
            suite,
            "testcase",
            classname=_xml_safe(execution.suite.name),
            name=_xml_safe(evidence.case.name),
            time=f"{evidence.duration_ms / 1000:.3f}",
        )
        if evidence.failure:
            ElementTree.SubElement(
                element, "failure", message=_xml_safe(evidence_text(evidence.failure))
            )
        elif evidence.status == "incomplete":
            ElementTree.SubElement(element, "skipped")
    ElementTree.indent(suite)
    return '<?xml version="1.0" encoding="UTF-8"?>\n' + ElementTree.tostring(
        suite, encoding="unicode"
    )


def _json(analysis: FailureAnalysis, cases: list[CaseEvidence]) -> str:
    return json.dumps(
        {
            **analysis.model_dump(mode="json"),
            "cases": [
                {
                    "test_case_id": str(e.case.id),
                    "name": e.case.name,
                    "test_type": e.case.test_type,
                    "status": e.status,
                    "duration_ms": e.duration_ms,
                }
                for e in cases
            ],
        },
        indent=2,
    )


def generate_report(
    session: Session, execution_id: uuid.UUID, report_format: str
) -> TestReport:
    execution = get_execution(session, execution_id)
    analysis = analyze(session, execution_id)
    cases = case_evidence(session, execution_id)
    if report_format == "junit":
        content = _junit(execution, cases)
    elif report_format == "json":
        content = _json(analysis, cases)
    else:
        content = _markdown(session, execution, analysis, cases)

    artifact_type, extension = FORMATS[report_format]
    REPORTS_DIR.mkdir(exist_ok=True)
    path = REPORTS_DIR / f"{execution.id}.{extension}"
    path.write_text(content, encoding="utf-8")

    artifact = session.scalar(
        select(ExecutionArtifact).where(
            ExecutionArtifact.execution_id == execution.id,
            ExecutionArtifact.artifact_type == artifact_type,
        )
    )
    if artifact is None:
        artifact = ExecutionArtifact(execution_id=execution.id, artifact_type=artifact_type)
        session.add(artifact)
    artifact.storage_path = str(path)
    artifact.extra_metadata = {"execution_status": execution.status}

    return TestReport(
        execution_id=execution.id,
        format=report_format,
        path=str(path),
        content=content[:MAX_RETURNED],
        content_truncated=len(content) > MAX_RETURNED,
    )
