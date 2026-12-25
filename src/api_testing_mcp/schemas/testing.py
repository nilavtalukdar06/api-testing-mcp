from __future__ import annotations

import uuid
from datetime import datetime
from typing import Any, Literal

from pydantic import BaseModel, ConfigDict, Field, model_validator

from .analysis import BaselineSummary
from .execution import Params

TestType = Literal["happy_path", "edge_case", "security"]
Phase = Literal["test", "setup", "cleanup"]
Priority = Literal["low", "medium", "high", "critical"]
Operator = Literal[
    "equals",
    "not_equals",
    "in",
    "not_in",
    "exists",
    "type",
    "contains",
    "less_than",
]


class _Spec(BaseModel):
    model_config = ConfigDict(extra="forbid")


class AssertionSpec(_Spec):
    field: str = Field(description="status, duration_ms, headers.<name> or body.<path>")
    operator: Operator
    expected: Any = None


class RequestTemplate(_Spec):
    method: str
    url: str = Field(description="Path relative to the API's base URL")
    headers: dict[str, str] = Field(default_factory=dict)
    params: Params = Field(default_factory=dict)
    body: Any = None
    use_auth: bool = True


class StepSpec(_Spec):
    name: str
    endpoint_id: uuid.UUID | None = None
    request: RequestTemplate
    extract: dict[str, str] = Field(
        default_factory=dict, description="Variable name to response expression"
    )
    assertions: list[AssertionSpec] = Field(default_factory=list)
    timeout_ms: int | None = Field(None, gt=0)


class TestCaseSpec(_Spec):
    api_id: uuid.UUID
    name: str = Field(min_length=1)
    description: str | None = None
    test_type: TestType
    priority: Priority = "medium"
    phase: Phase = Field(
        "test",
        description=(
            "setup cases run first and share the values they extract with every "
            "test; cleanup cases always run last, with all extracted values"
        ),
    )
    steps: list[StepSpec] = Field(min_length=1)

    @model_validator(mode="before")
    @classmethod
    def drop_draft_fields(cls, data: Any) -> Any:
        """Let an edited draft be passed back as it was received."""
        if cls is TestCaseSpec and isinstance(data, dict):
            extra = (
                "draft_id", "requires_variables", "test_case_id", "suite_id", "is_enabled"
            )
            return {k: v for k, v in data.items() if k not in extra}
        return data


class TestCaseDraft(TestCaseSpec):
    draft_id: str
    requires_variables: list[str]
    """Variables to set before this can run."""


class TestCaseDetails(TestCaseSpec):
    test_case_id: uuid.UUID
    suite_id: uuid.UUID
    is_enabled: bool
    requires_variables: list[str]
    """Variables that neither the case nor the suite's setup provides."""


class GeneratedTests(BaseModel):
    api_id: uuid.UUID
    test_cases: list[TestCaseDraft]
    notes: list[str]


class TestCaseSummary(BaseModel):
    test_case_id: uuid.UUID
    name: str
    test_type: str
    priority: str
    phase: str
    is_enabled: bool
    step_count: int


class TestSuiteSummary(BaseModel):
    suite_id: uuid.UUID
    api_id: uuid.UUID
    name: str
    description: str | None
    test_case_count: int
    step_count: int
    test_types: dict[str, int]
    test_cases: list[TestCaseSummary]
    baselines: list[BaselineSummary]
    created_at: datetime
