import { openai } from "@ai-sdk/openai";
import { QdrantClient } from "@qdrant/js-client-rest";
import { embedMany } from "ai";
import { z } from "zod";

const CHUNK_SOURCE = "website-docs";
const PAGE_SOURCE = "website-docs-pages";
const HITS_PER_QUERY = 20;
const PAGES_TTL = 5 * 60 * 1000;

const pagePayload = z.object({
  content: z.string(),
  metadata: z.object({
    url: z.string(),
    title: z.string(),
    description: z.string(),
    headings: z.array(z.string()),
  }),
});
const hitPayload = z.object({ metadata: z.object({ slug: z.string() }) });

export type Page = z.infer<typeof pagePayload>["metadata"] & {
  content: string;
};

export type Docs = {
  /** Every page of the documentation. */
  pages: () => Promise<Page[]>;
  /** For each query, the URLs of the matching pages, best first. */
  search: (queries: string[], signal: AbortSignal) => Promise<string[][]>;
};

function connect() {
  const url = process.env.QDRANT_URL;
  if (!url) throw new Error("QDRANT_URL is not set");
  const client = new QdrantClient({
    url,
    apiKey: process.env.QDRANT_API_KEY || undefined,
    checkCompatibility: false,
  });
  const collection = process.env.QDRANT_COLLECTION || "api-testing-docs";
  return { client, collection };
}

async function loadPages(): Promise<Page[]> {
  const { client, collection } = connect();
  const { points } = await client.scroll(collection, {
    filter: {
      must: [{ key: "metadata.source", match: { value: PAGE_SOURCE } }],
    },
    limit: 1000,
    with_payload: true,
  });
  if (!points.length) {
    throw new Error(`No pages in ${collection}. Run "bun run ingest:docs"`);
  }
  return points
    .map((point) => {
      const { content, metadata } = pagePayload.parse(point.payload);
      return { ...metadata, content };
    })
    .sort((a, b) => a.url.localeCompare(b.url));
}

let cached: { pages: Promise<Page[]>; expires: number } | undefined;

function pages(): Promise<Page[]> {
  if (!cached || cached.expires < Date.now()) {
    const entry = { pages: loadPages(), expires: Date.now() + PAGES_TTL };
    entry.pages.catch(() => {
      if (cached === entry) cached = undefined;
    });
    cached = entry;
  }
  return cached.pages;
}

async function search(queries: string[], abortSignal: AbortSignal) {
  const { client, collection } = connect();
  const { embeddings } = await embedMany({
    model: openai.embeddingModel("text-embedding-3-small"),
    values: queries,
    abortSignal,
  });
  const results = await client.queryBatch(collection, {
    searches: embeddings.map((query) => ({
      query,
      filter: {
        must: [
          {
            key: "metadata.source",
            match: { any: [CHUNK_SOURCE, PAGE_SOURCE] },
          },
        ],
      },
      limit: HITS_PER_QUERY,
      with_payload: ["metadata.slug"],
    })),
  });
  return results.map(({ points }) => {
    const urls = points.map(
      ({ payload }) => `/docs/${hitPayload.parse(payload).metadata.slug}`,
    );
    return [...new Set(urls)];
  });
}

export const qdrantDocs: Docs = { pages, search };
