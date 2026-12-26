import type { OpenAILanguageModelResponsesOptions } from "@ai-sdk/openai";
import {
  createUIMessageStreamResponse,
  isStepCount,
  streamText,
  tool,
  toUIMessageStream,
  type LanguageModel,
  type ModelMessage,
  type UIMessageChunk,
} from "ai";
import { Hono } from "hono";
import { bodyLimit } from "hono/body-limit";
import { z } from "zod";
import {
  buildInstructions,
  citedPages,
  openPages,
  pickPages,
} from "./context.js";
import type { Docs, Page } from "./search.js";

const MAX_QUESTION_LENGTH = 2000;
const MAX_ANSWER_LENGTH = 8000;
const MAX_HISTORY = 9;
const MAX_STEPS = 3;

const chatRequest = z.object({
  messages: z
    .array(
      z.object({
        role: z.enum(["user", "assistant"]),
        parts: z.array(
          z.object({ type: z.string(), text: z.string().optional() }),
        ),
      }),
    )
    .min(1)
    .max(200),
});

function readMessages(body: unknown): ModelMessage[] | undefined {
  const request = chatRequest.safeParse(body);
  if (!request.success) return undefined;
  const messages = request.data.messages
    .slice(-MAX_HISTORY)
    .map(({ role, parts }) => ({
      role,
      content: parts
        .map((part) => (part.type === "text" ? (part.text ?? "") : ""))
        .filter(Boolean)
        .join("\n\n")
        .trim(),
    }))
    .filter(({ content }) => content);
  if (messages.at(-1)?.role !== "user") return undefined;
  const tooLong = messages.some(
    ({ role, content }) =>
      role === "user" && content.length > MAX_QUESTION_LENGTH,
  );
  if (tooLong) return undefined;
  return messages.map(({ role, content }) => ({
    role,
    content: content.slice(0, MAX_ANSWER_LENGTH),
  }));
}

function searchQueries(messages: ModelMessage[]): string[] {
  const [question, previous] = messages
    .filter(({ role }) => role === "user")
    .map(({ content }) => String(content))
    .reverse();
  return previous ? [question!, `${previous}\n${question}`] : [question!];
}

function answerStream(pages: Page[]) {
  let answer = "";
  return new TransformStream<UIMessageChunk, UIMessageChunk>({
    transform(chunk, controller) {
      if (chunk.type.startsWith("tool-")) return;
      if (chunk.type === "text-delta") answer += chunk.delta;
      if (chunk.type === "finish") {
        for (const { url, title } of citedPages(answer, pages)) {
          controller.enqueue({ type: "source-url", sourceId: url, url, title });
        }
      }
      controller.enqueue(chunk);
    },
  });
}

export function chatRoute({
  model,
  docs,
}: {
  model: LanguageModel;
  docs: Docs;
}) {
  const route = new Hono();

  route.post("/", bodyLimit({ maxSize: 256 * 1024 }), async (c) => {
    const messages = readMessages(await c.req.json().catch(() => undefined));
    if (!messages) return c.json({ error: "Invalid messages" }, 400);

    const abortSignal = c.req.raw.signal;
    const [pages, matches] = await Promise.all([
      docs.pages(),
      docs.search(searchQueries(messages), abortSignal),
    ]);

    const given = pickPages(pages, matches);
    const result = streamText({
      model,
      instructions: buildInstructions(pages, given),
      messages,
      tools: {
        openPages: tool({
          description:
            "Read whole documentation pages from the page list. Open every page you need in one call.",
          inputSchema: z.object({
            urls: z
              .array(z.string())
              .min(1)
              .describe("Page URLs from the list, such as /docs/installation"),
          }),
          execute: ({ urls }) => openPages(pages, given, urls),
        }),
      },
      stopWhen: isStepCount(MAX_STEPS),
      prepareStep: ({ stepNumber }) =>
        stepNumber === MAX_STEPS - 1 ? { toolChoice: "none" } : {},
      maxOutputTokens: 4000,
      abortSignal,
      providerOptions: {
        openai: {
          reasoningEffort: "low",
          store: false,
        } satisfies OpenAILanguageModelResponsesOptions,
      },
    });
    return createUIMessageStreamResponse({
      stream: toUIMessageStream({
        stream: result.stream,
        sendReasoning: false,
        onError: () => "The answer could not be completed",
      }).pipeThrough(answerStream(pages)),
    });
  });

  return route;
}
