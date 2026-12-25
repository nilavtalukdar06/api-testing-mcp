from __future__ import annotations
import uuid
from datetime import datetime
from typing import Any
from sqlalchemy import (
    JSON,
    TIMESTAMP,
    CheckConstraint,
    DateTime,
    ForeignKey,
    Index,
    String,
    Text,
    UniqueConstraint,
    func,
    text,
    true,
)
from sqlalchemy.dialects import postgresql
from sqlalchemy.orm import Mapped, mapped_column, relationship
from .db import Base

JSONColumn = JSON(none_as_null=True).with_variant(
    postgresql.JSONB(none_as_null=True), "postgresql"
)

def _one_of(table: str, column: str, *values: str) -> CheckConstraint:
    allowed = ", ".join(f"'{value}'" for value in values)
    return CheckConstraint(f"{column} IN ({allowed})", name=f"ck_{table}_{column}")

def _fk(target: str, ondelete: str = "CASCADE") -> ForeignKey:
    return ForeignKey(target, ondelete=ondelete)

class UUIDPrimaryKeyMixin:
    id: Mapped[uuid.UUID] = mapped_column(
        primary_key=True, default=uuid.uuid4, sort_order=-1
    )
class CreatedAtMixin:
    created_at: Mapped[datetime] = mapped_column(
        TIMESTAMP, server_default=func.now(), sort_order=1
    )
class UpdatedAtMixin:
    updated_at: Mapped[datetime] = mapped_column(
        TIMESTAMP, server_default=func.now(), onupdate=func.now(), sort_order=2
    )
class Workspace(UUIDPrimaryKeyMixin, CreatedAtMixin, UpdatedAtMixin, Base):
    __tablename__ = "workspaces"
    name: Mapped[str] = mapped_column(String)
    slug: Mapped[str] = mapped_column(String, unique=True)
    projects: Mapped[list[Project]] = relationship(
        back_populates="workspace", cascade="all, delete-orphan", passive_deletes=True
    )
class Project(UUIDPrimaryKeyMixin, CreatedAtMixin, Base):
    __tablename__ = "projects"
    workspace_id: Mapped[uuid.UUID] = mapped_column(
        ForeignKey("workspaces.id", ondelete="CASCADE"), index=True
    )
    name: Mapped[str] = mapped_column(String)
    description: Mapped[str | None] = mapped_column(Text)
    workspace: Mapped[Workspace] = relationship(back_populates="projects")
    apis: Mapped[list[Api]] = relationship(
        back_populates="project", cascade="all, delete-orphan", passive_deletes=True
    )
class Api(UUIDPrimaryKeyMixin, CreatedAtMixin, UpdatedAtMixin, Base):
    __tablename__ = "apis"
    project_id: Mapped[uuid.UUID] = mapped_column(
        ForeignKey("projects.id", ondelete="CASCADE"), index=True
    )
    name: Mapped[str] = mapped_column(String)
    description: Mapped[str | None] = mapped_column(Text)
    base_url: Mapped[str] = mapped_column(Text)
    spec_url: Mapped[str | None] = mapped_column(Text)
    default_environment_id: Mapped[uuid.UUID | None] = mapped_column(
        ForeignKey(
            "environments.id",
            name="fk_apis_default_environment_id",
            ondelete="SET NULL",
            use_alter=True,
        )
    )
    project: Mapped[Project] = relationship(back_populates="apis")
    environments: Mapped[list[Environment]] = relationship(
        back_populates="api",
        foreign_keys="Environment.api_id",
        cascade="all, delete-orphan",
        passive_deletes=True,
    )
    default_environment: Mapped[Environment | None] = relationship(
        foreign_keys=[default_environment_id], post_update=True
    )
    specs: Mapped[list[ApiSpec]] = relationship(
        back_populates="api", cascade="all, delete-orphan", passive_deletes=True
    )
    auth_profiles: Mapped[list[AuthProfile]] = relationship(
        back_populates="api", cascade="all, delete-orphan", passive_deletes=True
    )
    test_suites: Mapped[list[TestSuite]] = relationship(
        back_populates="api", cascade="all, delete-orphan", passive_deletes=True
    )
class Environment(UUIDPrimaryKeyMixin, CreatedAtMixin, Base):
    __tablename__ = "environments"
    __table_args__ = (UniqueConstraint("api_id", "name"),)

    api_id: Mapped[uuid.UUID] = mapped_column(
        ForeignKey("apis.id", ondelete="CASCADE")
    )
    name: Mapped[str] = mapped_column(String)
    base_url: Mapped[str] = mapped_column(Text)
    is_active: Mapped[bool] = mapped_column(default=True, server_default=true())

    api: Mapped[Api] = relationship(back_populates="environments", foreign_keys=[api_id])
    variables: Mapped[list[EnvironmentVariable]] = relationship(
        back_populates="environment",
        cascade="all, delete-orphan",
        passive_deletes=True,
    )
class EnvironmentVariable(UUIDPrimaryKeyMixin, CreatedAtMixin, Base):
    __tablename__ = "environment_variables"
    __table_args__ = (UniqueConstraint("environment_id", "key"),)

    environment_id: Mapped[uuid.UUID] = mapped_column(
        ForeignKey("environments.id", ondelete="CASCADE")
    )
    key: Mapped[str] = mapped_column(String)
    value_encrypted: Mapped[str] = mapped_column(Text)
    is_secret: Mapped[bool] = mapped_column(default=True, server_default=true())
    environment: Mapped[Environment] = relationship(back_populates="variables")
class ApiSpec(UUIDPrimaryKeyMixin, Base):
    __tablename__ = "api_specs"
    __table_args__ = (Index(None, "api_id", "content_hash"),)
    api_id: Mapped[uuid.UUID] = mapped_column(_fk("apis.id"))
    version: Mapped[str] = mapped_column(String)
    source_url: Mapped[str | None] = mapped_column(Text)
    spec_document: Mapped[dict[str, Any]] = mapped_column(JSONColumn)
    content_hash: Mapped[str] = mapped_column(String)
    discovered_at: Mapped[datetime] = mapped_column(
        TIMESTAMP, server_default=func.now()
    )
    api: Mapped[Api] = relationship(back_populates="specs")
    endpoints: Mapped[list[Endpoint]] = relationship(
        back_populates="api_spec", cascade="all, delete-orphan", passive_deletes=True
    )
class Endpoint(UUIDPrimaryKeyMixin, Base):
    __tablename__ = "endpoints"
    __table_args__ = (UniqueConstraint("api_spec_id", "method", "path"),)
    api_spec_id: Mapped[uuid.UUID] = mapped_column(_fk("api_specs.id"))
    method: Mapped[str] = mapped_column(String)
    path: Mapped[str] = mapped_column(Text)
    operation_id: Mapped[str | None] = mapped_column(String)
    summary: Mapped[str | None] = mapped_column(Text)
    request_schema: Mapped[dict[str, Any] | None] = mapped_column(JSONColumn)
    response_schema: Mapped[dict[str, Any] | None] = mapped_column(JSONColumn)
    security_scheme: Mapped[list[Any] | None] = mapped_column(JSONColumn)
    tags: Mapped[list[str] | None] = mapped_column(JSONColumn)
    api_spec: Mapped[ApiSpec] = relationship(back_populates="endpoints")
class AuthProfile(UUIDPrimaryKeyMixin, CreatedAtMixin, Base):
    __tablename__ = "auth_profiles"
    __table_args__ = (
        _one_of(
            "auth_profiles", "auth_type", "bearer", "api_key", "basic", "oauth2"
        ),
    )
    api_id: Mapped[uuid.UUID] = mapped_column(_fk("apis.id"), index=True)
    environment_id: Mapped[uuid.UUID] = mapped_column(
        _fk("environments.id"), index=True
    )
    name: Mapped[str] = mapped_column(String)
    auth_type: Mapped[str] = mapped_column(String)
    configuration: Mapped[dict[str, Any]] = mapped_column(JSONColumn)
    api: Mapped[Api] = relationship(back_populates="auth_profiles")
    environment: Mapped[Environment] = relationship()
class RequestExecution(UUIDPrimaryKeyMixin, CreatedAtMixin, Base):
    """A one-off HTTP request, outside any test suite."""

    __tablename__ = "request_executions"
    api_id: Mapped[uuid.UUID | None] = mapped_column(_fk("apis.id"), index=True)
    environment_id: Mapped[uuid.UUID | None] = mapped_column(
        _fk("environments.id", "SET NULL"), index=True
    )
    method: Mapped[str] = mapped_column(String)
    url: Mapped[str] = mapped_column(Text)
    status_code: Mapped[int | None]
    duration_ms: Mapped[int | None]
    error_message: Mapped[str | None] = mapped_column(Text)
    # Headers and bodies may carry tokens, so they are encrypted at rest.
    payload_encrypted: Mapped[str] = mapped_column(Text)
class TestSuite(UUIDPrimaryKeyMixin, CreatedAtMixin, UpdatedAtMixin, Base):
    __tablename__ = "test_suites"
    api_id: Mapped[uuid.UUID] = mapped_column(_fk("apis.id"), index=True)
    name: Mapped[str] = mapped_column(String)
    description: Mapped[str | None] = mapped_column(Text)
    api: Mapped[Api] = relationship(back_populates="test_suites")
    test_cases: Mapped[list[TestCase]] = relationship(
        back_populates="suite",
        cascade="all, delete-orphan",
        passive_deletes=True,
        order_by="TestCase.execution_order",
    )
    executions: Mapped[list[TestExecution]] = relationship(
        back_populates="suite", cascade="all, delete-orphan", passive_deletes=True
    )
    baselines: Mapped[list[TestBaseline]] = relationship(
        back_populates="suite", cascade="all, delete-orphan", passive_deletes=True
    )
class TestCase(UUIDPrimaryKeyMixin, CreatedAtMixin, Base):
    __tablename__ = "test_cases"
    __table_args__ = (
        _one_of("test_cases", "test_type", "happy_path", "edge_case", "security"),
        _one_of("test_cases", "priority", "low", "medium", "high", "critical"),
    )
    suite_id: Mapped[uuid.UUID] = mapped_column(_fk("test_suites.id"), index=True)
    endpoint_id: Mapped[uuid.UUID | None] = mapped_column(
        _fk("endpoints.id", "SET NULL"), index=True
    )
    name: Mapped[str] = mapped_column(String)
    description: Mapped[str | None] = mapped_column(Text)
    test_type: Mapped[str] = mapped_column(String)
    priority: Mapped[str] = mapped_column(
        String, default="medium", server_default="medium"
    )
    execution_order: Mapped[int] = mapped_column(default=0, server_default=text("0"))
    is_enabled: Mapped[bool] = mapped_column(default=True, server_default=true())
    suite: Mapped[TestSuite] = relationship(back_populates="test_cases")
    endpoint: Mapped[Endpoint | None] = relationship()
    steps: Mapped[list[TestStep]] = relationship(
        back_populates="test_case",
        cascade="all, delete-orphan",
        passive_deletes=True,
        order_by="TestStep.step_order",
    )
    assertions: Mapped[list[Assertion]] = relationship(
        back_populates="test_case",
        cascade="all, delete-orphan",
        passive_deletes=True,
    )
class TestStep(UUIDPrimaryKeyMixin, Base):
    __tablename__ = "test_steps"
    __table_args__ = (Index(None, "test_case_id", "step_order"),)
    test_case_id: Mapped[uuid.UUID] = mapped_column(_fk("test_cases.id"))
    endpoint_id: Mapped[uuid.UUID | None] = mapped_column(
        _fk("endpoints.id", "SET NULL"), index=True
    )
    step_order: Mapped[int]
    name: Mapped[str] = mapped_column(String)
    request_config: Mapped[dict[str, Any]] = mapped_column(JSONColumn, default=dict)
    extract_variables: Mapped[dict[str, Any] | None] = mapped_column(JSONColumn)
    timeout_ms: Mapped[int | None]

    test_case: Mapped[TestCase] = relationship(back_populates="steps")
    endpoint: Mapped[Endpoint | None] = relationship()
    assertions: Mapped[list[Assertion]] = relationship(
        back_populates="test_step", cascade="all", passive_deletes=True
    )
class Assertion(UUIDPrimaryKeyMixin, CreatedAtMixin, Base):
    __tablename__ = "assertions"
    test_case_id: Mapped[uuid.UUID] = mapped_column(_fk("test_cases.id"), index=True)
    test_step_id: Mapped[uuid.UUID | None] = mapped_column(
        _fk("test_steps.id"), index=True
    )
    field: Mapped[str] = mapped_column(String)
    operator: Mapped[str] = mapped_column(String)
    expected_value: Mapped[Any] = mapped_column(JSONColumn, nullable=True)
    test_case: Mapped[TestCase] = relationship(back_populates="assertions")
    test_step: Mapped[TestStep | None] = relationship(back_populates="assertions")
class TestExecution(UUIDPrimaryKeyMixin, CreatedAtMixin, Base):
    __tablename__ = "test_executions"
    __table_args__ = (
        _one_of(
            "test_executions",
            "status",
            "pending",
            "running",
            "completed",
            "failed",
            "cancelled",
        ),
        _one_of("test_executions", "trigger_source", "mcp", "manual", "scheduled"),
    )
    suite_id: Mapped[uuid.UUID] = mapped_column(_fk("test_suites.id"), index=True)
    environment_id: Mapped[uuid.UUID] = mapped_column(
        _fk("environments.id"), index=True
    )
    status: Mapped[str] = mapped_column(
        String, default="pending", server_default="pending"
    )
    trigger_source: Mapped[str] = mapped_column(String)
    total_tests: Mapped[int] = mapped_column(default=0, server_default=text("0"))
    passed_tests: Mapped[int] = mapped_column(default=0, server_default=text("0"))
    failed_tests: Mapped[int] = mapped_column(default=0, server_default=text("0"))
    started_at: Mapped[datetime | None] = mapped_column(TIMESTAMP)
    completed_at: Mapped[datetime | None] = mapped_column(TIMESTAMP)
    suite: Mapped[TestSuite] = relationship(back_populates="executions")
    environment: Mapped[Environment] = relationship()
    step_results: Mapped[list[StepResult]] = relationship(
        back_populates="execution",
        cascade="all, delete-orphan",
        passive_deletes=True,
    )
    regression_results: Mapped[list[RegressionResult]] = relationship(
        back_populates="execution",
        cascade="all, delete-orphan",
        passive_deletes=True,
    )
    artifacts: Mapped[list[ExecutionArtifact]] = relationship(
        back_populates="execution",
        cascade="all, delete-orphan",
        passive_deletes=True,
    )
class StepResult(UUIDPrimaryKeyMixin, Base):
    __tablename__ = "step_results"
    __table_args__ = (
        _one_of("step_results", "status", "passed", "failed", "skipped"),
    )
    execution_id: Mapped[uuid.UUID] = mapped_column(
        _fk("test_executions.id"), index=True
    )
    test_case_id: Mapped[uuid.UUID] = mapped_column(_fk("test_cases.id"), index=True)
    test_step_id: Mapped[uuid.UUID] = mapped_column(_fk("test_steps.id"), index=True)
    status: Mapped[str] = mapped_column(String)
    request_data: Mapped[dict[str, Any] | None] = mapped_column(JSONColumn)
    response_data: Mapped[dict[str, Any] | None] = mapped_column(JSONColumn)
    actual_status_code: Mapped[int | None]
    duration_ms: Mapped[int | None]
    error_message: Mapped[str | None] = mapped_column(Text)
    executed_at: Mapped[datetime] = mapped_column(TIMESTAMP, server_default=func.now())
    execution: Mapped[TestExecution] = relationship(back_populates="step_results")
    test_case: Mapped[TestCase] = relationship()
    test_step: Mapped[TestStep] = relationship()
    assertion_results: Mapped[list[AssertionResult]] = relationship(
        back_populates="step_result",
        cascade="all, delete-orphan",
        passive_deletes=True,
    )
class AssertionResult(UUIDPrimaryKeyMixin, Base):
    __tablename__ = "assertion_results"
    __table_args__ = (_one_of("assertion_results", "status", "passed", "failed"),)
    step_result_id: Mapped[uuid.UUID] = mapped_column(
        _fk("step_results.id"), index=True
    )
    assertion_id: Mapped[uuid.UUID] = mapped_column(_fk("assertions.id"), index=True)
    status: Mapped[str] = mapped_column(String)
    actual_value: Mapped[Any] = mapped_column(JSONColumn, nullable=True)
    expected_value: Mapped[Any] = mapped_column(JSONColumn, nullable=True)
    error_message: Mapped[str | None] = mapped_column(Text)
    step_result: Mapped[StepResult] = relationship(back_populates="assertion_results")
    assertion: Mapped[Assertion] = relationship()
class TestBaseline(UUIDPrimaryKeyMixin, CreatedAtMixin, Base):
    __tablename__ = "test_baselines"
    suite_id: Mapped[uuid.UUID] = mapped_column(_fk("test_suites.id"), index=True)
    execution_id: Mapped[uuid.UUID] = mapped_column(
        _fk("test_executions.id"), index=True
    )
    name: Mapped[str] = mapped_column(String)
    suite: Mapped[TestSuite] = relationship(back_populates="baselines")
    execution: Mapped[TestExecution] = relationship()
    results: Mapped[list[BaselineResult]] = relationship(
        back_populates="baseline", cascade="all, delete-orphan", passive_deletes=True
    )
class BaselineResult(UUIDPrimaryKeyMixin, Base):
    __tablename__ = "baseline_results"
    baseline_id: Mapped[uuid.UUID] = mapped_column(
        _fk("test_baselines.id"), index=True
    )
    test_case_id: Mapped[uuid.UUID] = mapped_column(_fk("test_cases.id"), index=True)
    response_hash: Mapped[str] = mapped_column(String)
    status_code: Mapped[int]
    response_snapshot: Mapped[dict[str, Any] | None] = mapped_column(JSONColumn)
    baseline: Mapped[TestBaseline] = relationship(back_populates="results")
    test_case: Mapped[TestCase] = relationship()
class RegressionResult(UUIDPrimaryKeyMixin, CreatedAtMixin, Base):
    __tablename__ = "regression_results"
    __table_args__ = (
        _one_of(
            "regression_results",
            "regression_type",
            "status_change",
            "schema_change",
            "behavior_change",
        ),
        _one_of(
            "regression_results", "severity", "low", "medium", "high", "critical"
        ),
    )
    execution_id: Mapped[uuid.UUID] = mapped_column(
        _fk("test_executions.id"), index=True
    )
    baseline_id: Mapped[uuid.UUID] = mapped_column(
        _fk("test_baselines.id"), index=True
    )
    test_case_id: Mapped[uuid.UUID] = mapped_column(_fk("test_cases.id"), index=True)
    regression_type: Mapped[str] = mapped_column(String)
    expected_data: Mapped[dict[str, Any] | None] = mapped_column(JSONColumn)
    actual_data: Mapped[dict[str, Any] | None] = mapped_column(JSONColumn)
    severity: Mapped[str] = mapped_column(String)
    execution: Mapped[TestExecution] = relationship(
        back_populates="regression_results"
    )
    baseline: Mapped[TestBaseline] = relationship()
    test_case: Mapped[TestCase] = relationship()
class ExecutionArtifact(UUIDPrimaryKeyMixin, CreatedAtMixin, Base):
    __tablename__ = "execution_artifacts"
    __table_args__ = (
        _one_of(
            "execution_artifacts",
            "artifact_type",
            "junit",
            "json",
            "postman",
            "report",
        ),
    )
    execution_id: Mapped[uuid.UUID] = mapped_column(
        _fk("test_executions.id"), index=True
    )
    artifact_type: Mapped[str] = mapped_column(String)
    storage_path: Mapped[str] = mapped_column(Text)
    extra_metadata: Mapped[dict[str, Any] | None] = mapped_column(
        "metadata", JSONColumn
    )
    execution: Mapped[TestExecution] = relationship(back_populates="artifacts")
class Example(Base):
    __tablename__ = "examples"
    id: Mapped[int] = mapped_column(primary_key=True)
    name: Mapped[str] = mapped_column(index=True)
    created_at: Mapped[datetime] = mapped_column(
        DateTime, server_default=func.now()
    )
    def __repr__(self) -> str:
        return f"Example(id={self.id!r}, name={self.name!r})"
