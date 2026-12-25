# api-testing-mcp

An MCP server that lets an AI assistant test backend APIs. It reads an API's
OpenAPI or Swagger document, generates test cases, runs them, explains the
failures, and compares runs to find regressions.

## Setup

Requires [Rust](https://rustup.rs) 1.89 or newer.

```sh
cargo build --release
```

This makes one program, `target/release/api-testing-mcp`. It needs nothing else
to run.

The server talks over stdio, so the MCP client starts it. For Claude Code:

```sh
claude mcp add api-testing -- /path/to/api-testing-mcp/target/release/api-testing-mcp
```

For clients configured with JSON:

```json
{
  "mcpServers": {
    "api-testing": {
      "command": "/path/to/api-testing-mcp/target/release/api-testing-mcp"
    }
  }
}
```

| Variable | Purpose | Default |
| --- | --- | --- |
| `API_TESTING_MCP_DATA_DIR` | Folder for the database, encryption key and reports | The project folder it was built in, or the system's place for application data if that folder is gone |
| `API_TESTING_MCP_SECRET_KEY` | Fernet key that encrypts stored variables | Created in `.secret.key` |

Keep `.secret.key`: without it, stored credentials cannot be read.

Data folders from the earlier version of this server keep working.

## A typical session

Ask the assistant for each step in plain words. The tools it uses are in brackets.

1. Register the API and an environment (`register_api`, `register_environment`).
2. Read its OpenAPI document (`discover_api`).
3. Set credentials and variables (`configure_auth`, `set_request_variables`).
4. Generate tests and save them as a suite (`generate_test_cases`, `save_test_suite`).
5. Run the suite (`run_test_suite`) and look into failures (`analyze_failure`).
6. Keep a good run as a baseline (`create_baseline`) and compare later runs
   with it (`detect_regressions`).

Tests send real requests, including POST and DELETE. Use a development or
staging environment.

## Tools

| Area | Tools |
| --- | --- |
| APIs and environments | `register_api` `update_api` `unregister_api` `list_apis` `get_api_details` `register_environment` `update_environment` `switch_environment` `delete_environment` |
| Discovery | `discover_api` `refresh_api_schema` `list_endpoints` `inspect_endpoint` `get_api_schema` |
| Requests | `execute_request` `execute_batch_requests` `configure_auth` `set_request_variables` `delete_request_variable` `extract_response_variables` `get_execution_details` |
| Writing tests | `generate_test_cases` `generate_edge_cases` `generate_security_tests` `generate_workflow_tests` `save_test_suite` `add_test_cases` `list_test_suites` `get_test_case` `update_test_case` `delete_test_suite` `get_test_coverage` |
| Running tests | `run_test_suite` `run_test_case` `run_test_scenario` `rerun_failed_tests` `stop_test_execution` `get_test_results` `list_test_executions` `clear_history` |
| Validation | `validate_response_schema` `assert_response` `compare_responses` `validate_api_contract` |
| Analysis | `analyze_failure` `get_failure_details` `create_baseline` `delete_baseline` `detect_regressions` `generate_test_report` |
| Export | `export_postman_collection` `export_test_results` `get_test_summary` |

## How tests work

**Variables.** `{{name}}` in a URL, header or body is replaced by an environment
variable or a value extracted from an earlier step. `{{name|json}}` keeps the
value's type, such as a number. Generated tests ask for the values they need, for
example `{{product_id}}`.

**Setup and cleanup.** A test case has a `phase`: `test` (the default), `setup`
or `cleanup`.

- Setup cases run first. Every test can use the values they extract, such as a
  token or the ID of a new record. If one fails, no tests run.
- Cleanup cases run last, even after a failure or a stop. They can use all
  extracted values.
- Tests do not see each other's values.
- If the server itself exits during a run, cleanup does not happen. The run is
  marked as cancelled the next time a server starts with no other one open.
- A setup case that logs in needs `use_auth: false` if the environment's auth
  uses the token it fetches.

**Secrets.** Secret variables are encrypted in the database, never returned by a tool,
and masked in stored requests and responses. Stored credentials are sent only
to the environment's own server.

## Limits

- Multipart file uploads are not supported.
- YAML documents are read as YAML 1.2, so an unquoted `no` or `on` is text.
- Whole numbers beyond 64 bits may lose precision.
- REST APIs over HTTP only: no GraphQL support, load testing or scheduled runs.
- OAuth works with client credentials only. For sign-in pages, get a token first
  or log in from a setup case.

## Development

```sh
cargo test
cargo test --test e2e
cargo fmt && cargo clippy --all-targets
```

The end-to-end tests start the server against local mock APIs, each with a
temporary data folder. If [Newman](https://github.com/postmanlabs/newman) is on
the `PATH`, an exported Postman collection is run too.

```
src/
  tools/       MCP tools, one module per area
  services/    The logic behind them
  schemas/     Inputs and results
  models.rs    Database tables
  db.rs        The database and its upgrades
migrations/    Database changes
tests/e2e/     End-to-end tests, one module per area
tests/data/    The agreed list of tools and database schema
```

After changing a tool on purpose, update the agreed list with
`UPDATE_TOOLS=1 cargo test --test e2e tools` and review the difference.

To change the database, add an SQL file to `migrations/`, list it in
`MIGRATIONS` in `src/db.rs`, and update `src/models.rs` and
`tests/data/schema.sql`. The server applies migrations when it starts. It first
copies an existing database to `app.before-<version>.db`.
