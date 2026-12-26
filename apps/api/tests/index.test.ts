import { expect, test } from "bun:test";
import app from "../src/index";

test("GET / names the service", async () => {
  const response = await app.request("/");
  expect(response.status).toBe(200);
  expect(await response.json()).toEqual({ name: "api-testing-mcp" });
});

test("GET /health reports ok", async () => {
  const response = await app.request("/health");
  expect(response.status).toBe(200);
  expect(await response.json()).toEqual({ status: "ok" });
});

test("unknown routes return a JSON 404", async () => {
  const response = await app.request("/missing");
  expect(response.status).toBe(404);
  expect(await response.json()).toEqual({ error: "Not found" });
});
