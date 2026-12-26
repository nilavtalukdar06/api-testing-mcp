import { SemanticChunker, type EmbedFunction } from "@chonkiejs/core";
import { Document } from "@langchain/core/documents";
import GithubSlugger from "github-slugger";
import matter from "gray-matter";
import type { RootContent } from "mdast";
import { toString } from "mdast-util-to-string";
import remarkGfm from "remark-gfm";
import remarkMdx from "remark-mdx";
import remarkParse from "remark-parse";
import { unified } from "unified";

export type Metadata = {
  slug: string;
  url: string;
  title: string;
  description: string;
  heading: string;
};

export type PageMetadata = Omit<Metadata, "heading"> & { headings: string[] };

export type Section = { metadata: Metadata; blocks: string[] };

const BLOCK_END = "\u001e";
const parser = unified().use(remarkParse).use(remarkGfm).use(remarkMdx);

export function parsePage(slug: string, source: string): Section[] {
  const { data, content } = matter(source);
  if (!data.title || !data.description) {
    throw new Error(`${slug} needs a title and a description`);
  }
  const page = {
    slug,
    title: String(data.title),
    description: String(data.description),
  };
  const slugger = new GithubSlugger();
  const parents: { depth: number; text: string }[] = [];
  const sections: Section[] = [
    { metadata: { ...page, url: `/docs/${slug}`, heading: "" }, blocks: [] },
  ];

  const visit = (node: RootContent) => {
    if (node.type === "heading") {
      const text = toString(node);
      while (parents.length && parents.at(-1)!.depth >= node.depth) {
        parents.pop();
      }
      parents.push({ depth: node.depth, text });
      sections.push({
        metadata: {
          ...page,
          url: `/docs/${slug}#${slugger.slug(text)}`,
          heading: parents.map((parent) => parent.text).join(" > "),
        },
        blocks: [],
      });
    } else if (node.type === "mdxJsxFlowElement") {
      const label = node.attributes.find(
        (attribute) =>
          attribute.type === "mdxJsxAttribute" && attribute.name === "of",
      )?.value;
      if (typeof label === "string") {
        sections.at(-1)!.blocks.push(`**${label}**`);
      }
      node.children.forEach(visit);
    } else {
      const { start, end } = node.position!;
      sections.at(-1)!.blocks.push(content.slice(start.offset, end.offset));
    }
  };
  parser.parse(content).children.forEach(visit);

  return sections.filter((section) => section.blocks.length > 0);
}

export function pageDocument(sections: Section[]): Document<PageMetadata> {
  const { slug, title, description } = sections[0]!.metadata;
  const headings = sections.map(({ metadata }) => metadata.heading);
  const body = sections.map(({ metadata: { heading, url }, blocks }) =>
    [heading && `## ${heading}\nURL: ${url}`, ...blocks]
      .filter(Boolean)
      .join("\n\n"),
  );
  return new Document({
    pageContent: [`# ${title}`, description, ...body].join("\n\n"),
    metadata: {
      slug,
      url: `/docs/${slug}`,
      title,
      description,
      headings: headings.filter(Boolean),
    },
  });
}

export function pageOutline({
  title,
  description,
  headings,
}: PageMetadata): string {
  return [title, description, ...headings].join("\n");
}

export async function chunkSections(
  sections: Section[],
  embeddings: EmbedFunction,
): Promise<Document<Metadata>[]> {
  const chunker = await SemanticChunker.create({
    embeddings,
    threshold: 0.5,
    chunkSize: 1500,
    similarityWindow: 1,
    delimiters: [BLOCK_END],
  });
  const chunks = await Promise.all(
    sections.map(async ({ metadata, blocks }) => {
      const parts = await chunker.chunk(blocks.join(BLOCK_END));
      const context = [metadata.title, metadata.heading]
        .filter(Boolean)
        .join(" > ");
      return parts.map(({ text }) => {
        const body = text.replaceAll(BLOCK_END, "\n\n").trim();
        return new Document({ pageContent: `${context}\n\n${body}`, metadata });
      });
    }),
  );
  return chunks.flat();
}
