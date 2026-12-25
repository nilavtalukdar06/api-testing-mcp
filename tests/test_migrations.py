"""Migrations must build exactly the schema the models describe."""

import pathlib
import sqlite3
import subprocess
import sys

from support import data_dir

CHECK = """
from alembic.autogenerate import compare_metadata
from alembic.migration import MigrationContext
from api_testing_mcp import init_db, models
from api_testing_mcp.db import Base, engine, get_session
init_db(); init_db()
with engine.connect() as connection:
    differences = compare_metadata(MigrationContext.configure(connection), Base.metadata)
    assert not differences, differences
    assert connection.exec_driver_sql("PRAGMA foreign_keys").scalar() == 1
"""


def run(root, code):
    done = subprocess.run(
        [sys.executable, "-c", code],
        env={"API_TESTING_MCP_DATA_DIR": root},
        capture_output=True,
        text=True,
    )
    assert done.returncode == 0, done.stderr
    assert done.stdout == ""  # stdout belongs to the MCP protocol


def test_new_database():
    root = data_dir()
    run(root, CHECK)
    assert not list(pathlib.Path(root).glob("app.before-*"))


def test_database_from_before_migrations():
    root = data_dir()
    run(root, CHECK)
    db = sqlite3.connect(f"{root}/app.db")
    # Back to how such a database looked: no version, no newer table or column.
    db.executescript(
        """
        DROP TABLE alembic_version;
        DROP TABLE request_executions;
        ALTER TABLE test_cases DROP COLUMN phase;
        CREATE TABLE examples (id INTEGER PRIMARY KEY, name VARCHAR NOT NULL);
        INSERT INTO workspaces (id, name, slug) VALUES ('a1', 'Kept', 'kept');
        """
    )
    db.close()
    run(root, CHECK)
    db = sqlite3.connect(f"{root}/app.db")
    assert db.execute("SELECT name FROM workspaces").fetchall() == [("Kept",)]
    backup = sqlite3.connect(next(pathlib.Path(root).glob("app.before-*.db")))
    assert backup.execute("SELECT count(*) FROM examples").fetchone() == (0,)


def test_two_servers_starting_together():
    root = data_dir()
    code = "from api_testing_mcp import init_db; init_db()"
    env = {"API_TESTING_MCP_DATA_DIR": root}
    both = [subprocess.Popen([sys.executable, "-c", code], env=env) for _ in range(2)]
    assert [p.wait() for p in both] == [0, 0]
