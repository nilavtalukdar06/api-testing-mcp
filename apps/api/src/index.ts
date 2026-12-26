import { xai } from "@ai-sdk/xai";
import { Hono } from "hono";
import { cors } from "hono/cors";
import { HTTPException } from "hono/http-exception";
import { chatRoute } from "./chat.js";
import { searchDocs } from "./search.js";

const app = new Hono();

app.use(
  "/chat",
  cors({
    origin: "*",
    allowMethods: ["POST"],
    allowHeaders: ["Content-Type"],
    maxAge: 86400,
  }),
);

app.get("/", (c) => c.json({ name: "api-testing-mcp" }));

app.get("/health", (c) => c.json({ status: "ok" }));

app.route("/chat", chatRoute({ model: xai("grok-4.7"), search: searchDocs }));

app.notFound((c) => c.json({ error: "Not found" }, 404));

app.onError((error, c) => {
  if (error instanceof HTTPException) return error.getResponse();
  console.error(error);
  return c.json({ error: "Internal server error" }, 500);
});

export default app;
