"""Authentication schemes: validation, storage and application to requests."""

from __future__ import annotations

import base64
import json
import threading
import time
from typing import Any, Literal

import httpx2
from fastmcp.exceptions import ToolError
from pydantic import BaseModel, ConfigDict, Field, ValidationError
from sqlalchemy import select
from sqlalchemy.orm import Session

from ...models import AuthProfile, Environment
from ...security import decrypt_value, encrypt_value
from ..validation import require_http_url
from .templating import substitute


class _Credentials(BaseModel):
    model_config = ConfigDict(extra="forbid")


class BearerCredentials(_Credentials):
    token: str
    prefix: str = "Bearer"


class ApiKeyCredentials(_Credentials):
    key: str
    name: str = "X-API-Key"
    location: Literal["header", "query"] = Field("header", alias="in")


class BasicCredentials(_Credentials):
    username: str
    password: str


class OAuth2Credentials(_Credentials):
    """The client credentials grant."""

    token_url: str
    client_id: str
    client_secret: str
    scope: str | None = None
    client_auth: Literal["basic", "body"] = "basic"


AUTH_TYPES: dict[str, type[_Credentials]] = {
    "bearer": BearerCredentials,
    "api_key": ApiKeyCredentials,
    "basic": BasicCredentials,
    "oauth2": OAuth2Credentials,
}
SECRET_FIELDS = ("token", "key", "password", "client_secret")


def parse_credentials(auth_type: str, credentials: dict[str, Any]) -> _Credentials:
    try:
        parsed = AUTH_TYPES[auth_type].model_validate(credentials)
    except ValidationError as error:
        # Report field names only; the values may be secrets.
        problems = "; ".join(
            f"{'.'.join(map(str, e['loc']))}: {e['msg']}" for e in error.errors()
        )
        raise ToolError(f"Invalid {auth_type} credentials: {problems}") from None
    if isinstance(parsed, OAuth2Credentials):
        require_http_url(parsed.token_url, "token_url")
    return parsed


def find_profile(session: Session, environment: Environment) -> AuthProfile | None:
    return session.scalar(
        select(AuthProfile).where(AuthProfile.environment_id == environment.id)
    )


def save_profile(
    session: Session,
    environment: Environment,
    auth_type: str,
    credentials: dict[str, Any],
) -> None:
    """Replace the environment's auth. `auth_type` "none" just removes it."""
    encrypted = None
    if auth_type != "none":
        parsed = parse_credentials(auth_type, credentials)
        document = parsed.model_dump(mode="json", by_alias=True)
        encrypted = encrypt_value(json.dumps(document))

    if profile := find_profile(session, environment):
        session.delete(profile)
    if encrypted:
        session.add(
            AuthProfile(
                api=environment.api,
                environment=environment,
                name=auth_type,
                auth_type=auth_type,
                configuration={"encrypted": encrypted},
            )
        )
    session.flush()


def load_credentials(profile: AuthProfile) -> _Credentials:
    document = json.loads(decrypt_value(profile.configuration["encrypted"]))
    return parse_credentials(profile.auth_type, document)


def resolve_credentials(
    profile: AuthProfile, variables: dict[str, str]
) -> _Credentials:
    """Load credentials, filling in any `{{variable}}` they reference."""
    credentials = load_credentials(profile)
    values = credentials.model_dump(by_alias=True)
    try:
        return type(credentials).model_validate(substitute(values, variables))
    except ToolError as error:
        raise ToolError(
            f"Auth configuration: {error}. Set it, or pass use_auth=false."
        ) from None


def secret_values(credentials: _Credentials) -> set[str]:
    values = credentials.model_dump()
    return {values[name] for name in SECRET_FIELDS if name in values}


def basic_header(username: str, password: str) -> str:
    return "Basic " + base64.b64encode(f"{username}:{password}".encode()).decode()


_tokens: dict[tuple[str, ...], tuple[str, float]] = {}
_tokens_lock = threading.Lock()


def fetch_oauth2_token(credentials: OAuth2Credentials, timeout: float) -> str:
    """Return an access token, reusing a cached one until shortly before expiry.

    Raises ValueError or httpx2.HTTPError if no token can be obtained.
    """
    cache_key = (
        credentials.token_url,
        credentials.client_id,
        credentials.client_secret,
        credentials.scope or "",
    )
    with _tokens_lock:
        token, expires_at = _tokens.get(cache_key, ("", 0.0))
        if time.monotonic() < expires_at:
            return token

        data = {"grant_type": "client_credentials"}
        headers = {"Accept": "application/json"}
        if credentials.scope:
            data["scope"] = credentials.scope
        if credentials.client_auth == "basic":
            headers["Authorization"] = basic_header(
                credentials.client_id, credentials.client_secret
            )
        else:
            data["client_id"] = credentials.client_id
            data["client_secret"] = credentials.client_secret

        response = httpx2.post(
            credentials.token_url, data=data, headers=headers, timeout=timeout
        )
        if not response.is_success:
            raise ValueError(f"OAuth2 token request: HTTP {response.status_code}")
        body = response.json()
        token = body.get("access_token") if isinstance(body, dict) else None
        if not isinstance(token, str):
            raise ValueError("OAuth2 token response has no access_token")
        lifetime = body.get("expires_in")
        if isinstance(lifetime, (int, float)):
            _tokens[cache_key] = (token, time.monotonic() + lifetime - 30)
        return token
