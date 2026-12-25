from .db import get_session, init_db
from .server import create_server


def main() -> None:
    init_db()
    create_server().run()
