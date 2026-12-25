"""Remember generated test cases so they can be saved by ID.

Drafts live in memory only and are lost when the server restarts.
"""

from __future__ import annotations

import secrets
import threading
from collections import OrderedDict

from fastmcp.exceptions import ToolError

from ...schemas import TestCaseDraft, TestCaseSpec
from .builder import variable_name
from ..execution.templating import PLACEHOLDER

MAX_DRAFTS = 2000
_drafts: OrderedDict[str, TestCaseSpec] = OrderedDict()
_lock = threading.Lock()


def required_variables(case: TestCaseSpec) -> list[str]:
    """Placeholders that no earlier step of the case provides."""
    provided: set[str] = set()
    required: dict[str, None] = {}
    for step in case.steps:
        for name, _ in PLACEHOLDER.findall(step.request.model_dump_json()):
            if name not in provided:
                required[name] = None
        provided.update(map(variable_name, step.extract))
    return list(required)


def remember(cases: list[TestCaseSpec]) -> list[TestCaseDraft]:
    drafts = []
    with _lock:
        for case in cases:
            draft_id = f"draft-{secrets.token_hex(4)}"
            _drafts[draft_id] = case
            drafts.append(
                TestCaseDraft(
                    **dict(case),
                    draft_id=draft_id,
                    requires_variables=required_variables(case),
                )
            )
        while len(_drafts) > MAX_DRAFTS:
            _drafts.popitem(last=False)
    return drafts


def recall(draft_id: str) -> TestCaseSpec:
    with _lock:
        case = _drafts.get(draft_id)
    if case is None:
        raise ToolError(f"Unknown draft {draft_id!r}; generate the test cases again")
    return case
