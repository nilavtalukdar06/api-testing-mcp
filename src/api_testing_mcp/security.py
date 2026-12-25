"""Encryption for environment variable values stored in the database."""

from __future__ import annotations

import os
from functools import lru_cache

from cryptography.fernet import Fernet

from .db import DB_PATH

KEY_ENV_VAR = "API_TESTING_MCP_SECRET_KEY"
KEY_PATH = DB_PATH.parent / ".secret.key"


def _load_or_create_key() -> bytes:
    if key := os.environ.get(KEY_ENV_VAR):
        return key.encode()
    try:
        # O_EXCL: never overwrite a key that already protects stored values.
        fd = os.open(KEY_PATH, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    except FileExistsError:
        return KEY_PATH.read_bytes().strip()
    key_bytes = Fernet.generate_key()
    with os.fdopen(fd, "wb") as key_file:
        key_file.write(key_bytes)
    return key_bytes


@lru_cache(maxsize=1)
def _cipher() -> Fernet:
    return Fernet(_load_or_create_key())


def encrypt_value(value: str) -> str:
    return _cipher().encrypt(value.encode()).decode()


def decrypt_value(token: str) -> str:
    return _cipher().decrypt(token.encode()).decode()
