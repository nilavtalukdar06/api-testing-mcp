"""Alembic environment. `init_db` passes in its connection; the command line
opens its own."""

from alembic import context

from api_testing_mcp import models  # noqa: F401
from api_testing_mcp.db import Base, engine


def run(connection) -> None:
    context.configure(
        connection=connection,
        target_metadata=Base.metadata,
        render_as_batch=True,  # SQLite cannot alter most things in place.
    )
    with context.begin_transaction():
        context.run_migrations()


if (given := context.config.attributes.get("connection")) is not None:
    run(given)
else:
    with engine.connect() as own:
        run(own)
        own.commit()
