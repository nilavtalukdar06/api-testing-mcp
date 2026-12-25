from __future__ import annotations

import uuid

from fastmcp.exceptions import ToolError
from sqlalchemy import select
from sqlalchemy.orm import Session

from ..models import Api, Project, Workspace
from .validation import require_base_url, require_http_url, require_name

DEFAULT_WORKSPACE_SLUG = "default"
DEFAULT_PROJECT_NAME = "default"


def get_api(session: Session, api_id: uuid.UUID) -> Api:
    api = session.get(Api, api_id)
    if api is None:
        raise ToolError(f"No API registered with id {api_id}")
    return api


def _default_project(session: Session) -> Project:
    """Return the project that holds registered APIs, creating it if needed."""
    workspace = session.scalar(
        select(Workspace).where(Workspace.slug == DEFAULT_WORKSPACE_SLUG)
    )
    if workspace is None:
        workspace = Workspace(name="Default", slug=DEFAULT_WORKSPACE_SLUG)
        session.add(workspace)
        session.flush()

    project = session.scalar(
        select(Project).where(
            Project.workspace_id == workspace.id,
            Project.name == DEFAULT_PROJECT_NAME,
        )
    )
    if project is None:
        project = Project(workspace=workspace, name=DEFAULT_PROJECT_NAME)
        session.add(project)
        session.flush()
    return project


def register_api(
    session: Session, name: str, base_url: str, spec_url: str | None = None
) -> Api:
    name = require_name(name)
    base_url = require_base_url(base_url)
    if spec_url is not None:
        spec_url = require_http_url(spec_url, "spec_url")

    project = _default_project(session)
    existing = session.scalar(
        select(Api).where(Api.project_id == project.id, Api.name == name)
    )
    if existing is not None:
        raise ToolError(f"An API named {name!r} already exists (id {existing.id})")

    api = Api(project=project, name=name, base_url=base_url, spec_url=spec_url)
    session.add(api)
    session.flush()
    return api


def update_api(
    session: Session,
    api_id: uuid.UUID,
    name: str | None = None,
    base_url: str | None = None,
    spec_url: str | None = None,
    description: str | None = None,
) -> Api:
    api = get_api(session, api_id)
    if name is not None:
        name = require_name(name)
        taken = session.scalar(
            select(Api).where(
                Api.project_id == api.project_id, Api.name == name, Api.id != api.id
            )
        )
        if taken is not None:
            raise ToolError(f"An API named {name!r} already exists (id {taken.id})")
        api.name = name
    if base_url is not None:
        api.base_url = require_base_url(base_url)
    if spec_url is not None:
        api.spec_url = require_http_url(spec_url, "spec_url")
    if description is not None:
        api.description = description
    session.flush()
    return api


def unregister_api(session: Session, api_id: uuid.UUID) -> tuple[str, int]:
    """Delete an API and everything under it. Returns (name, environment count)."""
    api = get_api(session, api_id)
    removed = (api.name, len(api.environments))
    session.delete(api)
    session.flush()
    return removed


def list_apis(session: Session) -> list[Api]:
    return list(session.scalars(select(Api).order_by(Api.name)))
