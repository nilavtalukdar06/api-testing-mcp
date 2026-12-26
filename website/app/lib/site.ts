declare const __SERVER_VERSION__: string;

const repo = "https://github.com/nilavtalukdar06/api-testing-mcp";

export const site = {
  name: "API Testing MCP",
  description:
    "An MCP server that lets AI coding agents test backend APIs. It reads your OpenAPI document, generates tests, runs them, explains failures and finds regressions.",
  version: __SERVER_VERSION__,
  repo,
  issues: `${repo}/issues`,
  security: `${repo}/security`,
  mcp: "https://modelcontextprotocol.io",
};

export const dockerRun =
  "docker run -i --rm --pull=never --add-host=host.docker.internal:host-gateway -v api-testing-data:/data api-testing-mcp";
