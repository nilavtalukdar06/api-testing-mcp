"""Run the real server over stdio against a throwaway data directory."""

from __future__ import annotations

import os
import pathlib
import sys
import tempfile

from fastmcp.client.transports import StdioTransport

DATA = pathlib.Path(__file__).parent / "data"


def data_dir() -> str:
    # Resolved, because macOS puts temporary files behind a symlink.
    return str(pathlib.Path(tempfile.mkdtemp(prefix="api-testing-mcp-")).resolve())


def server(root: str) -> StdioTransport:
    return StdioTransport(
        sys.executable,
        ["-c", "from api_testing_mcp import main; main()"],
        env={"PATH": os.environ["PATH"], "API_TESTING_MCP_DATA_DIR": root},
        cwd=root,
        log_file=pathlib.Path(root, "server.log"),
        keep_alive=False,  # As real clients do, end the server on disconnect.
    )
