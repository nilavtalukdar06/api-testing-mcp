export type PageData = { title: string; description: string };

const BLOCK = /^---\n([\s\S]*?)\n---\n/;

export function parseFrontmatter(source: string): PageData {
  const lines = source.match(BLOCK)?.[1].split("\n") ?? [];
  const fields = Object.fromEntries(
    lines.map((line) => {
      const colon = line.indexOf(":");
      return [line.slice(0, colon).trim(), line.slice(colon + 1).trim()];
    }),
  );
  if (!fields.title || !fields.description) {
    throw new Error("A page needs a title and a description");
  }
  return { title: fields.title, description: fields.description };
}

export function stripFrontmatter(source: string) {
  return source.replace(BLOCK, "").trim();
}
