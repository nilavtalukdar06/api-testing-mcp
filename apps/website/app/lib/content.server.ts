import Slugger from "github-slugger";
import {
  parseFrontmatter,
  stripFrontmatter,
  type PageData,
} from "./frontmatter";
import { docPages, isToolPage } from "./nav";
import { site } from "./site";
import { toolAreaMarkdown, toolAreas } from "./tools.server";

const sources = import.meta.glob<string>("../content/docs/**/*.mdx", {
  query: "?raw",
  import: "default",
  eager: true,
});

type Page = PageData & { markdown: string };

function readPage(slug: string): Page | undefined {
  if (isToolPage(slug)) {
    const area = toolAreas.find((area) => `tools/${area.slug}` === slug);
    return (
      area && {
        title: area.title,
        description: area.description,
        markdown: toolAreaMarkdown(area),
      }
    );
  }
  const source = sources[`../content/docs/${slug}.mdx`];
  if (!source) return undefined;
  const markdown = stripFrontmatter(source)
    .replace(
      /^<Variant of="(\w+)">$/gm,
      (_, name) => `**${name[0].toUpperCase()}${name.slice(1)}**`,
    )
    .replace(/^<\/?[A-Z].*>$\n?/gm, "")
    .replace(/\n{3,}/g, "\n\n");
  return { ...parseFrontmatter(source), markdown };
}

export function pageMarkdown(slug: string): string | undefined {
  const page = readPage(slug);
  return page && `# ${page.title}\n\n${page.description}\n\n${page.markdown}\n`;
}

export type SearchEntry = {
  to: string;
  title: string;
  page: string;
  text: string;
  isTool: boolean;
};

export function searchEntries(): SearchEntry[] {
  return docPages.flatMap(({ slug, title: page }) => {
    const { markdown, description } = readPage(slug)!;
    const isTool = isToolPage(slug);
    const slugger = new Slugger();
    const [, ...sections] = `\n${withoutCode(markdown)}`.split(/\n(?=#{2,4} )/);
    const entries = sections
      .map((section) => {
        const [heading, ...lines] = section.split("\n");
        const title = plain(heading.replace(/^#+ /, ""));
        return {
          id: slugger.slug(title),
          title,
          text: plain(lines.join(" ")).slice(0, 400),
        };
      })
      .filter((entry) => entry.title !== "Parameters")
      .map(({ id, ...entry }) => ({
        ...entry,
        to: `/docs/${slug}#${id}`,
        page,
        isTool,
      }));
    return [
      {
        to: `/docs/${slug}`,
        title: page,
        page,
        text: description,
        isTool: false,
      },
      ...entries,
    ];
  });
}

const withoutCode = (markdown: string) =>
  markdown.replace(/^```[\s\S]*?^```$/gm, "");

const plain = (markdown: string) =>
  markdown
    .replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
    .replace(/&nbsp;|\[!\w+\]|[`*>|\\]|:?-{3,}:?/g, " ")
    .replace(/\s+/g, " ")
    .trim();

export function llmsText(): string {
  const links = docPages.map(({ slug, group }) => {
    const { title, description } = readPage(slug)!;
    const label = isToolPage(slug) ? `${group}: ${title}` : title;
    return `- [${label}](/docs/${slug}.md): ${description}`;
  });
  return `# ${site.name}\n\n> ${site.description}\n\n## Docs\n\n${links.join("\n")}\n`;
}
