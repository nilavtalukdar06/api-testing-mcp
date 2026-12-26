# api-testing-mcp

An [MCP](https://modelcontextprotocol.io) server that lets AI coding agents test
backend APIs. It reads an API's OpenAPI or Swagger document, generates test
cases, runs them, explains the failures and compares runs to find regressions.

It is a single Rust program with an embedded SQLite database. It works with
Claude Code, Codex and any other MCP client that can start a local server.

> [!WARNING]
> Tests send real requests, including `POST`, `PUT` and `DELETE`. Point it at a
> development or staging environment, not at production.

## Contents

- [Features](#features)
- [How it works](#how-it-works)
- [Requirements](#requirements)
- [Installation](#installation)
- [Claude Code](#claude-code)
- [Codex](#codex)
- [Other MCP clients](#other-mcp-clients)
- [Quick start](#quick-start)
- [Writing and running tests](#writing-and-running-tests)
- [Tool reference](#tool-reference)
- [Configuration](#configuration)
- [Data and backups](#data-and-backups)
- [Security](#security)
- [Troubleshooting](#troubleshooting)
- [Limits](#limits)
- [Contributing](#contributing)
- [License](#license)

## Features

- **Discovery** from OpenAPI 3.x and Swagger 2.0 documents, in JSON or YAML.
- **Test generation** for successful calls, edge cases, security checks and
  multi-step workflows.
- **Test runs** with setup and cleanup phases, assertions, and values passed from
  one step to the next.
- **Analysis** that separates likely API defects from mistakes in the test setup.
- **Regression detection** against a saved baseline.
- **Reports and exports** in Markdown, JSON, JUnit XML and Postman v2.1.
- **Secret handling**: secrets are encrypted at rest and masked in results.

## How it works

```mermaid
flowchart LR
    Agent["Claude Code, Codex<br>or another MCP client"] <-->|MCP over stdio| Server[api-testing-mcp]
    Server <-->|HTTP| API[Your API]
    Server <--> Data[(SQLite database,<br>encryption key, reports)]
```

The client starts the server when it needs it and talks to it over standard input
and output. The server opens no network port.

## Requirements

One of these:

| Way to run | You need | Good for |
| --- | --- | --- |
| Docker image | Docker | Most users. No Rust toolchain needed |
| Native binary | Git, [Rust](https://rustup.rs) 1.89 or newer, and a C compiler | Contributors, and APIs that only listen on `localhost` |

## Installation

The Docker image is on
[Docker Hub](https://hub.docker.com/r/nilavtalukdar1/api_testing_mcp),
for amd64 and arm64.

To build the server yourself or to install a plugin, you also need the code:

```sh
git clone https://github.com/nilavtalukdar06/api-testing-mcp.git
cd api-testing-mcp
```

Then get **one** of the following.

### Docker image

Download the published image and give it the short name that the commands and
plugins here use:

```sh
docker pull nilavtalukdar1/api_testing_mcp:latest
docker tag nilavtalukdar1/api_testing_mcp:latest api-testing-mcp
```

To build it yourself instead, for example to include your own changes, run this
in the cloned folder. It takes a few minutes the first time:

```sh
docker build -t api-testing-mcp .
```

### Native binary

```sh
cargo build --release
```

The program is `target/release/api-testing-mcp`. It keeps its data in the
root of the repository it was built from. If you move or copy the program, set
[`API_TESTING_MCP_DATA_DIR`](#configuration) so that the data has a fixed home.
The native build is tested on macOS and Linux, not on Windows.

### Updating

If you downloaded the image:

```sh
docker pull nilavtalukdar1/api_testing_mcp:latest
docker tag nilavtalukdar1/api_testing_mcp:latest api-testing-mcp
```

If you built it, run this in the cloned folder:

```sh
git pull
docker build -t api-testing-mcp .
```

For a native binary, run `cargo build --release` in place of the second command.
If you use a plugin, run `git pull` in the cloned folder too.
Then restart your MCP client. Your data is kept, and the database is upgraded if
needed.

## Claude Code

Use **one** of the two methods below. Using both registers the same server twice.

### As a plugin

The plugin configures the server for you. It runs the Docker image, so
[get that](#docker-image) first.

Inside Claude Code, started in the cloned folder:

```
/plugin marketplace add ./
/plugin install api-testing@api-testing-mcp
```

Or from a terminal:

```sh
claude plugin marketplace add ./
claude plugin install api-testing@api-testing-mcp
```

From another folder, give the path of the clone in place of `./`. Restart Claude
Code, or run `/reload-plugins`, then check the connection with `/mcp`.

To remove it:

```sh
claude plugin uninstall api-testing@api-testing-mcp
claude plugin marketplace remove api-testing-mcp
```

### As an MCP server

With Docker:

```sh
claude mcp add --scope user api-testing -- docker run -i --rm --pull=never --add-host=host.docker.internal:host-gateway -v api-testing-data:/data api-testing-mcp
```

With a native binary:

```sh
claude mcp add --scope user api-testing -- /absolute/path/to/api-testing-mcp
```

`--scope user` makes the server available in all your projects. Leave it out to
add it to the current project for yourself only. Check the result with
`claude mcp list`, and remove it with `claude mcp remove api-testing`.

### Sharing with a team

To offer the server to everyone who works on a repository, commit a `.mcp.json`
file at its root. Claude Code asks each person to approve it. Each person also
needs the image.

```json
{
  "mcpServers": {
    "api-testing": {
      "command": "docker",
      "args": [
        "run", "-i", "--rm", "--pull=never",
        "--add-host=host.docker.internal:host-gateway",
        "-v", "api-testing-data:/data",
        "api-testing-mcp"
      ]
    }
  }
}
```

### Permissions

Claude Code asks before it calls a tool. To allow tools in advance, add them to
`permissions.allow` in your settings. Their names depend on how you installed the
server:

| Installed as | Tool name |
| --- | --- |
| Plugin | `mcp__plugin_api-testing_api-testing__list_apis` |
| MCP server | `mcp__api-testing__list_apis` |

Allow read-only tools first. Tools that run requests can change data in your API.

## Codex

Use **one** of the two methods below.

### As a plugin

The plugin configures the server for you. It runs the Docker image, so
[get that](#docker-image) first. In the cloned folder:

```sh
codex plugin marketplace add ./
codex plugin add api-testing@api-testing-mcp
```

These commands were checked with Codex CLI 0.170.0. If your version has no
`plugin add` command, install the plugin from the plugin directory in the desktop
app.

To remove it:

```sh
codex plugin remove api-testing@api-testing-mcp
codex plugin marketplace remove api-testing-mcp
```

### As an MCP server

With Docker:

```sh
codex mcp add api-testing -- docker run -i --rm --pull=never --add-host=host.docker.internal:host-gateway -v api-testing-data:/data api-testing-mcp
```

With a native binary:

```sh
codex mcp add api-testing -- /absolute/path/to/api-testing-mcp
```

Codex saves this in `~/.codex/config.toml`. You can write it there yourself and
raise the timeouts:

```toml
[mcp_servers.api-testing]
command = "docker"
args = [
  "run", "-i", "--rm", "--pull=never",
  "--add-host=host.docker.internal:host-gateway",
  "-v", "api-testing-data:/data",
  "api-testing-mcp",
]
startup_timeout_sec = 60
tool_timeout_sec = 330
```

Codex gives a server 10 seconds to start and a tool 60 seconds to finish, unless
you set other values. Test runs return after 30 seconds by default and continue in
the background. Raise `tool_timeout_sec` if you ask for a longer
`wait_seconds`, which can be up to 300.

Check the result with `codex mcp list`, or `/mcp` in the Codex terminal. Remove it
with `codex mcp remove api-testing`.

## Other MCP clients

Any client that starts stdio servers will work. Most use this form:

```json
{
  "mcpServers": {
    "api-testing": {
      "command": "docker",
      "args": [
        "run", "-i", "--rm", "--pull=never",
        "--add-host=host.docker.internal:host-gateway",
        "-v", "api-testing-data:/data",
        "api-testing-mcp"
      ]
    }
  }
}
```

For a native binary, set `command` to its path and leave `args` out.

The Docker options matter:

| Option | Why |
| --- | --- |
| `-i` | Required. The client talks to the server over standard input |
| `--rm` | Removes the container when the client disconnects |
| `--pull=never` | Uses only the image on your computer, so it changes only when you update it |
| `--add-host=host.docker.internal:host-gateway` | Lets the server reach your computer on Linux |
| `-v api-testing-data:/data` | Keeps your data. Without it, everything is lost on disconnect |

## Quick start

Ask your agent in plain words. The tools it uses are shown in brackets.

1. > Register my API at `http://host.docker.internal:8000` as "shop", with a
   > development environment.

   (`register_api`, `register_environment`)

2. > Discover its endpoints.

   (`discover_api`, `list_endpoints`)

3. > Use this bearer token for requests: …

   (`configure_auth`)

4. > Generate happy path, edge case and security tests for the orders endpoints,
   > and save them as a suite called "orders".

   (`generate_test_cases`, `save_test_suite`)

5. > Run the suite and explain any failures.

   (`run_test_suite`, `analyze_failure`)

6. > Save this run as a baseline.

   (`create_baseline`)

7. After you change your API:

   > Run the suite again and tell me what regressed.

   (`run_test_suite`, `detect_regressions`)

With a native binary, use `http://localhost:8000` in step 1.

## Writing and running tests

### Variables

`{{name}}` in a URL, header or body is replaced by an environment variable or by a
value extracted from an earlier step. `{{name|json}}` keeps the value's type, such
as a number. Generated tests ask for the values they need, for example
`{{product_id}}`.

### Setup and cleanup

A test case has a `phase`: `test` (the default), `setup` or `cleanup`.

- Setup cases run first. Every test can use the values they extract, such as a
  token or the ID of a new record. If one fails, no tests run.
- Cleanup cases run last, even after a failure or a stop. They can use all
  extracted values.
- Tests do not see each other's values.
- A setup case that logs in needs `use_auth: false` if the environment's auth uses
  the token it fetches.
- If the server exits during a run, cleanup does not happen. The run is marked as
  cancelled the next time a server starts with no other one open. A container is
  removed when its client disconnects, so let runs finish first.

### Authentication

`configure_auth` sets the authentication of an API's active environment.
Supported types are bearer token, API key (header or query), basic and OAuth 2.0
client credentials. For sign-in pages, get a token first or log in from a setup
case.

## Tool reference

There are 53 tools.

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

Your MCP client shows each tool's description and parameters.

## Configuration

| Variable | Purpose | Default |
| --- | --- | --- |
| `API_TESTING_MCP_DATA_DIR` | Folder for the database, encryption key and reports | `/data` in the Docker image. For a native binary, the root of the repository it was built from, or the system's application data folder if that no longer exists |
| `API_TESTING_MCP_SECRET_KEY` | Fernet key that encrypts stored secrets | Created in `.secret.key` in the data folder |

Set variables for a native binary like this:

```sh
claude mcp add --scope user api-testing --env API_TESTING_MCP_DATA_DIR="$HOME/.api-testing-mcp" -- /absolute/path/to/api-testing-mcp
```

```sh
codex mcp add api-testing --env API_TESTING_MCP_DATA_DIR="$HOME/.api-testing-mcp" -- /absolute/path/to/api-testing-mcp
```

With Docker, add `-e API_TESTING_MCP_SECRET_KEY` before the image name to pass the
variable through from your client's environment.

## Data and backups

The data folder holds:

| File | Contents |
| --- | --- |
| `app.db` | APIs, environments, specs, suites and results |
| `.secret.key` | The key for stored secrets |
| `reports/` | Reports and exports |
| `app.before-<version>.db` | A copy made before a database upgrade |

The server creates and upgrades the database when it starts, so an upgrade needs
no extra step. To upgrade only, start the image without `-i`:

```sh
docker run --rm -v api-testing-data:/data api-testing-mcp
```

To copy the data out of the Docker volume, for a backup or to read a report:

```sh
docker create --name api-testing-backup -v api-testing-data:/data api-testing-mcp
docker cp api-testing-backup:/data ./api-testing-backup
docker rm api-testing-backup
```

The copy includes the encryption key, so store it as carefully as a password.

Without `.secret.key`, stored secrets cannot be read.

## Security

- **The agent sends the requests.** It can reach anything your computer or
  container can reach. Review tool calls before you approve them.
- **Secrets** marked as secret are encrypted in the database, not returned by
  tools, and masked in stored requests and responses.
- **The key sits next to the database** by default. Anyone who can read the data
  folder can decrypt the secrets. To keep them apart, supply the key in
  `API_TESTING_MCP_SECRET_KEY`.
- **Credentials stay on their server.** Stored credentials are sent only to the
  environment's own server, and requests do not follow redirects.
- **Responses are untrusted input.** An API's response reaches your agent, so be
  careful with APIs you do not control.

Please report vulnerabilities privately through the repository's Security tab,
not in a public issue.

## Troubleshooting

| Problem | What to do |
| --- | --- |
| The server fails to connect | Check that Docker is running, then run the `docker run` command yourself with `-i`. It should wait for input without errors |
| "No such image: api-testing-mcp" | [Download the image](#docker-image). After downloading, run the `docker tag` command too |
| Requests to `localhost` fail under Docker | Inside a container, `localhost` is the container. Use `host.docker.internal` |
| `host.docker.internal` fails on Linux | The API must listen on an address other than `127.0.0.1` |
| Data disappears between sessions | Add `-v api-testing-data:/data` |
| "Permission denied" with a folder mounted at `/data` on Linux | Add `--user "$(id -u):$(id -g)"` |
| "This value was stored with a different encryption key" | Restore the original `.secret.key`, or set the credentials and secrets again |
| Windows cannot run the image | Switch Docker Desktop to Linux containers |

The server writes errors to standard error, which most clients keep in their MCP
logs.

## Limits

- Multipart file uploads are not supported.
- REST APIs over HTTP only: no GraphQL, load testing or scheduled runs.
- OAuth works with client credentials only.
- YAML documents are read as YAML 1.2, so an unquoted `no` or `on` is text.
- Whole numbers beyond 64 bits may lose precision.

## Contributing

Issues and pull requests are welcome. Please open an issue before a large change.

### Development

The repository is a monorepo: a Cargo workspace for the server and an npm
workspace for the documentation site. Run their commands from the repository
root. The API in `apps/api` is a separate Bun project.

```sh
cargo test
cargo test --test e2e
cargo fmt --check
cargo clippy --all-targets -- -D warnings
```

The end-to-end tests start the server against local mock APIs, each with a
temporary data folder. If [Newman](https://github.com/postmanlabs/newman) is on
the `PATH`, an exported Postman collection is run too.

### Layout

```
apps/server/        The MCP server (Rust)
  src/
    tools/          MCP tools, one module per area
    services/       The logic behind them
    schemas/        Inputs and results
    models.rs       Database tables
    db.rs           The database and its upgrades
  migrations/       Database changes
  tests/e2e/        End-to-end tests, one module per area
  tests/data/       The agreed list of tools and database schema
apps/website/       The documentation site
apps/api/           An HTTP API (Hono and Bun), deployed to Vercel
  src/              Routes, and the documentation chatbot
  scripts/          The local server, and indexing the documentation in Qdrant
  tests/            Tests for the routes, the chatbot and the indexing
plugins/            The Claude Code and Codex plugin
.claude-plugin/     Claude Code marketplace
.agents/plugins/    Codex marketplace
Cargo.toml          Cargo workspace
package.json        npm workspace
Dockerfile          The server's Docker image
```

### Working on the website

The site needs [Node.js](https://nodejs.org) 22.22 or newer. From the repository root:

```sh
npm install
npm run dev         # start the site locally
npm run typecheck
npm run build       # write the static site to apps/website/build/client
npm run format
```

Pages are MDX files in `apps/website/app/content/docs`. The site reads the tool
list and the version number from `apps/server`, so it needs the whole repository
to build.

### Working on the API

`apps/api` is a [Hono](https://hono.dev) app in TypeScript. It needs
[Bun](https://bun.sh) 1.4 or newer, and has its own `bun.lock`, separate from the
npm workspace. The MCP server does not use it, and you do not need it to test
your APIs.

| Route | Response |
| --- | --- |
| `GET /` | The service name |
| `GET /health` | `{"status":"ok"}` |
| `POST /chat` | A streamed answer from the documentation chatbot |

Routes are in `apps/api/src/index.ts`. There is no authentication.

```sh
cd apps/api
bun install
bun run dev         # http://localhost:3000
bun run test
bun run typecheck
```

To deploy it, import the repository in Vercel and set the **Root Directory** to
`apps/api`. The first deployment goes to production. `apps/api/vercel.json`
selects Vercel's Bun runtime, which is in beta. Remove `bunVersion` to use
Node.js instead.

Keep `typeRoots` in `apps/api/tsconfig.json`. Vercel's build cannot find Bun's
types without it.

#### Indexing the documentation

A script splits the pages in `apps/website/app/content/docs` into chunks, creates
embeddings with OpenAI's `text-embedding-3-small`, and stores the chunks and the
whole pages in [Qdrant](https://qdrant.tech). It needs Node.js 22.18 or newer. In
`apps/api`:

```sh
cp .env.example .env   # then fill in the keys
bun install
bun run ingest:docs
```

| Variable | Purpose |
| --- | --- |
| `OPENAI_API_KEY` | Your OpenAI key |
| `QDRANT_URL` | The address of your Qdrant server |
| `QDRANT_API_KEY` | Only if your Qdrant server asks for one |
| `QDRANT_COLLECTION` | Defaults to `api-testing-docs` |

Pages are split at their headings.
[Chonkie](https://github.com/chonkie-inc/chonkiejs) then splits longer sections
where the meaning changes, and [LangChain](https://js.langchain.com) creates the
embeddings and stores them. Code blocks and tables stay whole. Run the script
again after changing the pages: it replaces what changed and removes what is gone.
The tool reference is not included.

There are two kinds of points, told apart by `metadata.source`. Chunks
(`website-docs`) are small, so that a search is precise. Pages
(`website-docs-pages`) hold a whole page, for the model to read, and are found by
their title, description and headings. The text is in `content`, and the page's
`title`, `description`, `slug` and `url` are in `metadata`. The collection must
use 1536-dimension vectors. The script creates it if it does not exist. The script
is not part of the deployed API.

#### Documentation chatbot

The **Ask AI** button on the documentation site opens a chatbot. The site sends
the question to `POST /chat`, which streams an answer from an OpenAI model with
links to its sources. It uses the [AI SDK](https://ai-sdk.dev) and
[AI Elements](https://elements.ai-sdk.dev).

For each question, the model gets:

- A list of every page with its description and headings, and the whole
  introduction, so that it can answer broad questions
- Up to five whole pages that match best. A follow-up question is searched both
  alone and together with the question before it
- A tool to open other pages from the list, which it can use twice before it has
  to answer

To set it up:

1. [Index the documentation](#indexing-the-documentation), so that there is
   something to search.
2. Run `bun run dev` in `apps/api`, and `npm run dev` in the repository root.

When you deploy, set these variables:

| Where | Variable | Value |
| --- | --- | --- |
| API | `OPENAI_API_KEY` | Your key |
| API | `QDRANT_URL`, `QDRANT_API_KEY`, `QDRANT_COLLECTION` | The same as for indexing. The server must be reachable from the internet |
| Website, when it is built | `VITE_API_URL` | The address of the API, without a slash at the end |

Without `VITE_API_URL`, the built site has no **Ask AI** button.

Any website or script can call `/chat`, and each question costs you money: usually
6,000 to 8,000 input tokens, and more when the model opens other pages. Before you
publish it, add a rate limit for `/chat` in Vercel's firewall and a spending limit
in the OpenAI console.

The model, `gpt-6.1-terra`, is set in `apps/api/src/index.ts`, its instructions
and the choice of pages in `apps/api/src/context.ts`, and the request limits in
`apps/api/src/chat.ts`. A question can have up to 2,000 characters, and the model
sees the last 9 messages. The chatbot only knows the indexed pages, so index them
again after changing them. The API keeps them in memory for five minutes. Index
the documentation before you deploy a new version of the API. For the parameters
of a tool, it links to the tool reference.

The introduction is part of every question. If you rename that page, change
`OVERVIEW` in `apps/api/src/context.ts`.

Questions go to OpenAI, with the recent messages, to find the pages and write the
answer. The API does not save conversations, and asks OpenAI not to store them.

| Problem | What to do |
| --- | --- |
| There is no **Ask AI** button | Set `VITE_API_URL` and build the site again |
| "The question could not be answered" | Check that the API is running, then read its log. A missing or wrong key is the usual cause |
| The API's log says "No pages in" and the collection's name | Index the documentation, with the same `QDRANT_COLLECTION` as the API |
| Answers say the documentation does not cover something it does | Index the documentation again |

### Changing tools or the database

After changing a tool on purpose, update the agreed list and review the
difference:

```sh
UPDATE_TOOLS=1 cargo test --test e2e tools_are
```

To change the database, work in `apps/server`: add an SQL file to `migrations/`,
list it in `MIGRATIONS` in `src/db.rs`, and update `src/models.rs` and
`tests/data/schema.sql`.

### Releasing

1. Set the new version in `apps/server/Cargo.toml` and in both `plugin.json`
   files under `plugins/api-testing/`.
2. Run the server and website checks above, and `docker build -t api-testing-mcp .`
3. Commit, tag and push.
4. Publish the image to Docker Hub, for both processor types:

   ```sh
   docker buildx build --platform linux/amd64,linux/arm64 \
     -t nilavtalukdar1/api_testing_mcp:<version> \
     -t nilavtalukdar1/api_testing_mcp:latest --push .
   ```

## License

No license has been chosen yet. Until one is added, the usual copyright rules
apply and others may not reuse or redistribute this code.
