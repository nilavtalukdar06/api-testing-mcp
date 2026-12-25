from __future__ import annotations
import uuid
from datetime import datetime
from pydantic import BaseModel
from ..models import Environment

class VariableInfo(BaseModel):
    key: str
    is_secret: bool

class EnvironmentInfo(BaseModel):
    id: uuid.UUID
    api_id: uuid.UUID
    name: str
    base_url: str
    is_active: bool
    variables: list[VariableInfo]
    created_at: datetime
    @classmethod
    def from_model(cls, environment: Environment) -> EnvironmentInfo:
        return cls(
            id=environment.id,
            api_id=environment.api_id,
            name=environment.name,
            base_url=environment.base_url,
            is_active=environment.is_active,
            variables=[
                VariableInfo(key=variable.key, is_secret=variable.is_secret)
                for variable in sorted(environment.variables, key=lambda v: v.key)
            ],
            created_at=environment.created_at,
        )
