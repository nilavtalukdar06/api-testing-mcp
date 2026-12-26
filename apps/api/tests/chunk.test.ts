import { expect, test } from "bun:test";
import { chunkSections, pageDocument, parsePage } from "../scripts/lib/chunk";

const page = (body: string) =>
  parsePage("guide", `---\ntitle: Guide\ndescription: How to\n---\n\n${body}`);

const byTopic = async (texts: string[]) =>
  texts.map((text) => (text.includes("cat") ? [1, 0] : [-1, 0]));

test("sections follow headings and link to them", () => {
  const sections = page("Intro.\n\n## Set `up`\n\nOne.\n\n### Again\n\nTwo.");
  expect(
    sections.map(({ metadata }) => [metadata.url, metadata.heading]),
  ).toEqual([
    ["/docs/guide", ""],
    ["/docs/guide#set-up", "Set up"],
    ["/docs/guide#again", "Set up > Again"],
  ]);
});

test("code blocks and tables stay whole", async () => {
  const code = "```sh\n## not a heading\n\nrun\n```";
  const table = "| A |\n| - |\n| one. two |";
  const sections = page(`${code}\n\n${table}`);
  expect(sections[0]!.blocks).toEqual([code, table]);
  const [chunk] = await chunkSections(sections, byTopic);
  expect(chunk!.pageContent).toBe(`Guide\n\n${code}\n\n${table}`);
});

test("variants become labels", () => {
  const body =
    '<Variants>\n<Variant of="docker">\n\nPull.\n\n</Variant>\n</Variants>';
  expect(page(body)[0]!.blocks).toEqual(["**docker**", "Pull."]);
});

test("a section splits where its topic changes", async () => {
  const cats = Array(4).fill("The cat sleeps on the warm sofa.");
  const dogs = Array(4).fill("A dog runs across the green field.");
  const chunks = await chunkSections(
    page([...cats, ...dogs].join("\n\n")),
    byTopic,
  );
  expect(chunks.map((chunk) => chunk.pageContent)).toEqual([
    ["Guide", ...cats].join("\n\n"),
    ["Guide", ...dogs].join("\n\n"),
  ]);
});

test("a page keeps its text, with a link for each section", () => {
  const { pageContent, metadata } = pageDocument(
    page("Intro.\n\n## Set up\n\nOne.\n\n### Again\n\nTwo."),
  );
  expect(metadata.url).toBe("/docs/guide");
  expect(metadata.headings).toEqual(["Set up", "Set up > Again"]);
  expect(pageContent).toBe(
    [
      "# Guide",
      "How to",
      "Intro.",
      "## Set up\nURL: /docs/guide#set-up",
      "One.",
      "## Set up > Again\nURL: /docs/guide#again",
      "Two.",
    ].join("\n\n"),
  );
});
