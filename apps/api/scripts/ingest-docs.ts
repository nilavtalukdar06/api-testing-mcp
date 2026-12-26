import { glob, readFile } from "node:fs/promises";
import { join, sep } from "node:path";
import { Document } from "@langchain/core/documents";
import { OpenAIEmbeddings } from "@langchain/openai";
import { QdrantVectorStore } from "@langchain/qdrant";
import { QdrantClient } from "@qdrant/js-client-rest";
import { v5 as uuid } from "uuid";
import {
  chunkSections,
  pageDocument,
  pageOutline,
  parsePage,
} from "./lib/chunk.ts";

const DOCS = join(import.meta.dirname, "../../website/app/content/docs");
const MODEL = "text-embedding-3-small";
const SOURCE = "website-docs";
const PAGE_SOURCE = "website-docs-pages";

function required(name: string): string {
  const value = process.env[name];
  if (!value) throw new Error(`Set ${name} in apps/api/.env`);
  return value;
}

async function readPages() {
  const files = (await Array.fromAsync(glob("**/*.mdx", { cwd: DOCS }))).sort();
  if (!files.length) throw new Error(`No pages found in ${DOCS}`);
  const pages = await Promise.all(
    files.map(async (file) => {
      const slug = file.replace(/\.mdx$/, "").replaceAll(sep, "/");
      return parsePage(slug, await readFile(join(DOCS, file), "utf8"));
    }),
  );
  console.log(`Read ${files.length} pages`);
  return pages.filter((sections) => sections.length > 0);
}

async function main() {
  const embeddings = new OpenAIEmbeddings({
    apiKey: required("OPENAI_API_KEY"),
    model: MODEL,
    stripNewLines: false,
    maxRetries: 2,
  });
  const store = new QdrantVectorStore(embeddings, {
    client: new QdrantClient({
      url: required("QDRANT_URL"),
      apiKey: process.env.QDRANT_API_KEY || undefined,
    }),
    collectionName: process.env.QDRANT_COLLECTION || "api-testing-docs",
    collectionConfig: { vectors: { size: 1536, distance: "Cosine" } },
  });

  const pages = await readPages();
  await store.ensureCollection();
  await store.client.createPayloadIndex(store.collectionName, {
    field_name: "metadata.source",
    field_schema: "keyword",
    wait: true,
  });

  const chunks = await chunkSections(pages.flat(), (texts) =>
    embeddings.embedDocuments(texts),
  );
  const documents = chunks.map(
    ({ pageContent, metadata }) =>
      new Document({
        id: uuid(`${SOURCE}:${metadata.url}:${pageContent}`, uuid.URL),
        pageContent,
        metadata: { ...metadata, source: SOURCE, model: MODEL },
      }),
  );
  console.log(`Split them into ${documents.length} chunks`);

  const pageDocuments = pages.map((sections) => {
    const { pageContent, metadata } = pageDocument(sections);
    return new Document({
      id: uuid(`${PAGE_SOURCE}:${metadata.url}`, uuid.URL),
      pageContent,
      metadata: { ...metadata, source: PAGE_SOURCE, model: MODEL },
    });
  });
  const outlines = await embeddings.embedDocuments(
    pages.map((sections) => pageOutline(pageDocument(sections).metadata)),
  );

  await store.addDocuments(documents);
  await store.addVectors(outlines, pageDocuments);
  await store.delete({
    filter: {
      must: [{ key: "metadata.source", match: { any: [SOURCE, PAGE_SOURCE] } }],
      must_not: [
        { has_id: [...documents, ...pageDocuments].map(({ id }) => id) },
      ],
    },
  });
  console.log(
    `Stored ${documents.length} chunks and ${pageDocuments.length} pages in ${store.collectionName}`,
  );
}

main().catch((error: unknown) => {
  console.error(error instanceof Error ? error.message : error);
  process.exit(1);
});
