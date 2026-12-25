from __future__ import annotations

import re
import uuid

from fastmcp.exceptions import ToolError
from sqlalchemy.orm import Session

from ..models import Api, Environment, EnvironmentVariable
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


def switch_environment(
    session: Session, api_id: uuid.UUID, environment_id: uuid.UUID
) -> Api:
    api = get_api(session, api_id)
    environment = session.get(Environment, environment_id)
    if environment is None or environment.api_id != api.id:
        raise ToolError(f"API {api.name!r} has no environment with id {environment_id}")
    _activate(api, environment)
    session.flush()
    return api
