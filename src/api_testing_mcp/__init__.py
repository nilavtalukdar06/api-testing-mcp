from .db import get_session, init_db
from .server import create_server
from .services.runs.runner import cancel_abandoned_runs


def main() -> None:
    init_db()
    cancel_abandoned_runs()
    create_server().run()
