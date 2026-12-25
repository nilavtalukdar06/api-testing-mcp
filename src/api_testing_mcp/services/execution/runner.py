"""Prepare, send and record requests.

Database sessions are closed while requests are in flight, and only one thread
touches the database.
"""

from __future__ import annotations

from concurrent.futures import ThreadPoolExecutor

from fastmcp.exceptions import ToolError

from ...db import get_session
from ...schemas import BatchItem, ExecutionResult, RequestSpec
from .prepare import PreparedRequest, prepare_request
from .records import describe_execution, record_execution
from .send import Outcome, send_request

BODY_LIMIT = 20_000
BATCH_BODY_LIMIT = 2_000
MAX_PARALLEL = 10


def _record(
    prepared: PreparedRequest, outcome: Outcome, body_limit: int
) -> ExecutionResult:
    with get_session() as session:
        execution = record_execution(session, prepared, outcome)
        details = describe_execution(session, execution, body_limit)
    fields = set(ExecutionResult.model_fields)
    return ExecutionResult(**details.model_dump(include=fields))


def run_request(spec: RequestSpec) -> ExecutionResult:
    with get_session() as session:
        prepared = prepare_request(session, spec)
    return _record(prepared, send_request(prepared), BODY_LIMIT)


def run_batch(specs: list[RequestSpec]) -> list[BatchItem]:
    """Run independent requests in parallel. One failing doesn't stop others."""
    items: list[BatchItem] = []
    ready: list[tuple[BatchItem, PreparedRequest]] = []
    with get_session() as session:
        for index, spec in enumerate(specs):
            item = BatchItem(index=index)
            items.append(item)
            try:
                ready.append((item, prepare_request(session, spec)))
            except ToolError as error:
                item.error = str(error)

    with ThreadPoolExecutor(max_workers=MAX_PARALLEL) as pool:
        outcomes = list(pool.map(send_request, [prepared for _, prepared in ready]))

    for (item, prepared), outcome in zip(ready, outcomes):
        item.result = _record(prepared, outcome, BATCH_BODY_LIMIT)
    return items
