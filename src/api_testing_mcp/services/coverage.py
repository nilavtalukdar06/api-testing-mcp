"""Which endpoints of the latest spec the saved tests reach."""

from __future__ import annotations

import uuid

from sqlalchemy import select
from sqlalchemy.orm import Session

from ..models import TestCase, TestSuite
from ..schemas import CoverageReport, PartlyTested
from .checks.contract import candidate_paths, match_operation
from .discovery import require_spec
from .generation.context import load_contexts, spec_base_path
from .generation.edge_cases import edge_cases

# Per list, so that a large API still gives a result a model can read.
MAX_LISTED = 100


def test_coverage(session: Session, api_id: uuid.UUID) -> CoverageReport:
    contexts = load_contexts(session, api_id)
    operations = {
        (c.operation.method, c.operation.path): c.operation for c in contexts
    }
    spec = require_spec(session, api_id)
    bases = [e.base_url for e in spec.api.environments] + [spec.api.base_url]
    base_path = spec_base_path(spec.spec_document)

    types: dict[tuple[str, str], set[str]] = {key: set() for key in operations}
    counts = dict.fromkeys(operations, 0)
    unknown: dict[str, None] = {}
    cases = session.scalars(
        select(TestCase)
        .join(TestSuite)
        .where(
            TestSuite.api_id == api_id, TestCase.is_enabled, TestCase.phase == "test"
        )
    )
    for case in cases:
        reached = set()
        for step in case.steps:
            # By method and path, since every spec version has its own endpoint
            # rows and a step may have been written by hand.
            if step.endpoint and (step.endpoint.method, step.endpoint.path) in operations:
                reached.add((step.endpoint.method, step.endpoint.path))
                continue
            method = step.request_config["method"].upper()
            url = step.request_config["url"]
            if "://" not in url:
                url = f"/{url.lstrip('/')}"
            operation = match_operation(
                operations, method, candidate_paths(url, bases, base_path)
            )
            if operation:
                reached.add((operation.method, operation.path))
            else:
                unknown[f"{method} {step.request_config['url']}"] = None
        for key in reached:
            types[key].add(case.test_type)
            counts[key] += 1

    untested, partly, fully = [], [], []
    for context in contexts:
        key = context.operation.method, context.operation.path
        applicable = ["happy_path", "edge_case"] + ["security"] * context.secured
        missing = [t for t in applicable if t not in types[key]]
        # Without parameters or a body there are no edge cases to ask for.
        if counts[key] and "edge_case" in missing and not edge_cases(context):
            missing.remove("edge_case")
        if not counts[key]:
            untested.append(context.label)
        elif missing:
            partly.append(
                PartlyTested(
                    endpoint=context.label,
                    test_cases=counts[key],
                    missing_test_types=missing,
                )
            )
        else:
            fully.append(context.label)
    tested = len(partly) + len(fully)
    lists = untested, partly, fully, list(unknown)
    return CoverageReport(
        api_id=api_id,
        endpoints=len(contexts),
        tested=tested,
        coverage_percent=round(100 * tested / len(contexts), 1) if contexts else 0.0,
        untested=untested[:MAX_LISTED],
        partly_tested=partly[:MAX_LISTED],
        fully_tested=fully[:MAX_LISTED],
        not_in_spec=list(unknown)[:MAX_LISTED],
        not_shown=sum(max(0, len(entries) - MAX_LISTED) for entries in lists),
    )
