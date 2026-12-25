from __future__ import annotations
import uuid
from datetime import datetime
from pydantic import BaseModel
from ..models import Api
from .environment import EnvironmentInfo

class ApiSummary(BaseModel):
    id: uuid.UUID
    name: str
    base_url: str
    spec_url: str | None
    active_environment_id: uuid.UUID | None
    active_environment_name: str | None
    effective_base_url: str
    @classmethod
    def from_model(cls, api: Api) -> ApiSummary:
        return cls(**_summary_fields(api))

class ApiDetails(ApiSummary):
    description: str | None
    workspace: str
    project: str
    environments: list[EnvironmentInfo]
    created_at: datetime
    updated_at: datetime
    @classmethod
    def from_model(cls, api: Api) -> ApiDetails:
        return cls(
            **_summary_fields(api),
            description=api.description,
            workspace=api.project.workspace.name,
            project=api.project.name,
            environments=[
                EnvironmentInfo.from_model(environment)
                for environment in sorted(api.environments, key=lambda e: e.name)
            ],
            created_at=api.created_at,
            updated_at=api.updated_at,
        )

class UnregisteredApi(BaseModel):
    id: uuid.UUID
    name: str
    environments_removed: int

def _summary_fields(api: Api) -> dict:
    active = api.default_environment
    return {
        "id": api.id,
        "name": api.name,
        "base_url": api.base_url,
        "spec_url": api.spec_url,
        "active_environment_id": active.id if active else None,
        "active_environment_name": active.name if active else None,
        "effective_base_url": active.base_url if active else api.base_url,
    }
