import { openai } from "@ai-sdk/openai";
import { QdrantClient } from "@qdrant/js-client-rest";
import { embed } from "ai";
import { z } from "zod";

const passage = z.object({
  content: z.string(),
  metadata: z.object({
    url: z.string(),
    title: z.string(),
    heading: z.string(),
  }),
});

export type Passage = z.infer<typeof passage>;
export type Search = (query: string, signal: AbortSignal) => Promise<Passage[]>;

export const searchDocs: Search = async (query, abortSignal) => {
  const url = process.env.QDRANT_URL;
  if (!url) throw new Error("QDRANT_URL is not set");
  const qdrant = new QdrantClient({
    url,
    apiKey: process.env.QDRANT_API_KEY || undefined,
    checkCompatibility: false,
  });
  const { embedding } = await embed({
    model: openai.embeddingModel("text-embedding-3-small"),
    value: query,
    abortSignal,
  });
  const { points } = await qdrant.query(
    process.env.QDRANT_COLLECTION || "api-testing-docs",
    {
      query: embedding,
      filter: {
        must: [{ key: "metadata.source", match: { value: "website-docs" } }],
      },
      limit: 6,
      with_payload: true,
    },
  );
  return points.map((point) => passage.parse(point.payload));
};
