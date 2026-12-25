from __future__ import annotations

import re
import uuid
from urllib.parse import urlsplit

from fastmcp.exceptions import ToolError
from sqlalchemy import select
from sqlalchemy.orm import Session

from ..models import (
    Api,
    AuthProfile,
    Environment,
    EnvironmentVariable,
    TestBaseline,
    TestExecution,
)
from ..schemas import Deleted
from ..security import encrypt_value
from .apis import get_api
from .validation import require_base_url, require_name

VARIABLE_KEY = re.compile(r"[A-Za-z_][A-Za-z0-9_.-]*")


def _build_variables(variables: dict[str, str]) -> list[EnvironmentVariable]:
    for key in variables:
        if not VARIABLE_KEY.fullmatch(key):
            raise ToolError(
                f"Invalid variable name {key!r}: use letters, digits, '_', '.' "
                "or '-', starting with a letter or '_'"
            )
    return [
        EnvironmentVariable(key=key, value_encrypted=encrypt_value(value))
        for key, value in variables.items()
    ]


def upsert_variables(
    environment: Environment, variables: dict[str, str], secret: dict[str, bool]
) -> None:
    """Add or overwrite variables; `secret` says which values to redact."""
    existing = {variable.key: variable for variable in environment.variables}
    for new in _build_variables(variables):
        new.is_secret = secret[new.key]
        if current := existing.get(new.key):
            current.value_encrypted = new.value_encrypted
            current.is_secret = new.is_secret
        else:
            environment.variables.append(new)


def ensure_active_environment(session: Session, api: Api) -> Environment:
    """Variables and auth live on environments, so create one if there is none."""
    if api.default_environment is None:
        environment = next(
            (e for e in api.environments if e.name == "default"), None
        ) or Environment(name="default", base_url=api.base_url)
        if environment not in api.environments:
            api.environments.append(environment)
        session.flush()
        _activate(api, environment)
        session.flush()
    return api.default_environment


def _activate(api: Api, environment: Environment) -> None:
    """Make `environment` the only active environment of `api`."""
    for other in api.environments:
        other.is_active = other is environment
    api.default_environment = environment


def register_environment(
    session: Session,
    api_id: uuid.UUID,
    name: str,
    base_url: str,
    variables: dict[str, str] | None = None,
) -> Environment:
    """Add an environment. The first one registered for an API becomes active."""
    api = get_api(session, api_id)
    name = require_name(name)
    if any(environment.name == name for environment in api.environments):
        raise ToolError(f"API {api.name!r} already has an environment named {name!r}")

    environment = Environment(
        name=name,
        base_url=require_base_url(base_url),
        is_active=False,
        variables=_build_variables(variables or {}),
    )
    api.environments.append(environment)
    session.flush()

    if api.default_environment is None:
        _activate(api, environment)
        session.flush()
    return environment


def get_environment(session: Session, api: Api, environment_id: uuid.UUID) -> Environment:
    environment = session.get(Environment, environment_id)
    if environment is None or environment.api_id != api.id:
        raise ToolError(f"API {api.name!r} has no environment with id {environment_id}")
    return environment


def _origin(url: str) -> tuple:
    parts = urlsplit(url)
    default = 443 if parts.scheme == "https" else 80
    return parts.scheme, parts.hostname, parts.port or default


def update_environment(
    session: Session,
    api_id: uuid.UUID,
    environment_id: uuid.UUID,
    name: str | None = None,
    base_url: str | None = None,
    keep_secrets: bool | None = None,
) -> tuple[Environment, bool]:
    """Returns the environment and whether its secrets were removed.

    Requests may only carry an environment's secrets to its own server, so
    pointing it at another server must be an explicit decision about them.
    """
    api = get_api(session, api_id)
    environment = get_environment(session, api, environment_id)
    if name is not None:
        name = require_name(name)
        if any(e.name == name and e is not environment for e in api.environments):
            raise ToolError(f"API {api.name!r} already has an environment named {name!r}")
        environment.name = name

    removed = False
    if base_url is not None:
        base_url = require_base_url(base_url)
        profiles = list(
            session.scalars(
                select(AuthProfile).where(AuthProfile.environment_id == environment.id)
            )
        )
        secrets = [v for v in environment.variables if v.is_secret]
        moved = _origin(base_url) != _origin(environment.base_url)
        if moved and (profiles or secrets):
            if keep_secrets is None:
                raise ToolError(
                    f"{base_url} is a different server, and this environment holds "
                    "credentials or secret variables. Pass keep_secrets=true to send "
                    "them there, or false to delete them."
                )
            if not keep_secrets:
                for profile in profiles:
                    session.delete(profile)
                for variable in secrets:
                    environment.variables.remove(variable)
                removed = True
        environment.base_url = base_url
    session.flush()
    return environment, removed


def delete_environment(
    session: Session, api_id: uuid.UUID, environment_id: uuid.UUID
) -> Deleted:
    api = get_api(session, api_id)
    environment = get_environment(session, api, environment_id)
    if api.default_environment is environment and len(api.environments) > 1:
        raise ToolError(
            f"{environment.name!r} is the active environment; use switch_environment "
            "to choose another first"
        )
    executions = list(
        session.scalars(
            select(TestExecution).where(TestExecution.environment_id == environment.id)
        )
    )
    if any(e.status in ("pending", "running") for e in executions):
        raise ToolError("A test execution is still running on this environment")
    baselines = session.scalars(
        select(TestBaseline.id).where(
            TestBaseline.execution_id.in_([e.id for e in executions])
        )
    ).all()
    deleted = Deleted(
        id=environment.id,
        name=environment.name,
        also_deleted={
            "variables": len(environment.variables),
            "test_executions": len(executions),
            "baselines": len(baselines),
        },
    )
    if api.default_environment is environment:
        api.default_environment = None
        session.flush()
    api.environments.remove(environment)
    session.flush()
    return deleted


def delete_variable(session: Session, api_id: uuid.UUID, name: str) -> Environment:
    """Delete a variable of the API's active environment."""
    api = get_api(session, api_id)
    environment = api.default_environment
    variables = environment.variables if environment else []
    variable = next((v for v in variables if v.key == name), None)
    if variable is None:
        raise ToolError(f"The active environment has no variable named {name!r}")
    environment.variables.remove(variable)
    session.flush()
    return environment


def switch_environment(
    session: Session, api_id: uuid.UUID, environment_id: uuid.UUID
) -> Api:
    api = get_api(session, api_id)
    environment = get_environment(session, api, environment_id)
    _activate(api, environment)
    session.flush()
    return api
