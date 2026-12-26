import { Hono } from "hono";

const app = new Hono();

app.get("/", (c) => c.json({ name: "api-testing-mcp" }));

app.get("/health", (c) => c.json({ status: "ok" }));

app.notFound((c) => c.json({ error: "Not found" }, 404));

app.onError((error, c) => {
  console.error(error);
  return c.json({ error: "Internal server error" }, 500);
});

export default app;
