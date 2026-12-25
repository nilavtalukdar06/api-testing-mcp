from .db import get_session, init_db
from .models import Example


def main() -> None:
    init_db()
    print("Hello from api-testing-mcp! Database initialized.")
