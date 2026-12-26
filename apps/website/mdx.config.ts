import type { Options } from "@mdx-js/rollup";
import rehypeShiki from "@shikijs/rehype";
import { transformerMetaHighlight } from "@shikijs/transformers";
import { Parser } from "acorn";
import type { Element, Root as HtmlRoot } from "hast";
import { toString } from "hast-util-to-string";
import type { Root as MarkdownRoot } from "mdast";
import rehypeSlug from "rehype-slug";
import remarkFrontmatter from "remark-frontmatter";
import remarkGfm from "remark-gfm";
import { visit } from "unist-util-visit";
import type { VFile } from "vfile";
import { parseFrontmatter } from "./app/lib/frontmatter";

function remarkPageData() {
  return (tree: MarkdownRoot, file: VFile) => {
    file.data.page = parseFrontmatter(String(file.value));
    tree.children = tree.children.filter((node) => node.type !== "yaml");
  };
}

function rehypeCallouts() {
  return (tree: HtmlRoot) => {
    visit(tree, "element", (node) => {
      if (node.tagName !== "blockquote") return;
      const first = node.children.find(
        (child): child is Element =>
          child.type === "element" && child.tagName === "p",
      );
      const text = first?.children[0];
      if (text?.type !== "text") return;
      const match = text.value.match(/^\[!(NOTE|TIP|WARNING)\]\s*/);
      if (!match) return;
      text.value = text.value.slice(match[0].length);
      node.properties["data-callout"] = match[1].toLowerCase();
    });
  };
}

function rehypeExportPage() {
  return (tree: HtmlRoot, file: VFile) => {
    const toc: { id: string; text: string; depth: number }[] = [];
    visit(tree, "element", (node) => {
      const depth = Number(node.tagName.match(/^h([2-4])$/)?.[1]);
      if (!depth) return;
      toc.push({
        id: String(node.properties.id),
        text: toString(node),
        depth,
      });
    });
    const handle = JSON.stringify({ ...(file.data.page as object), toc });
    const value = [
      `import { docMeta } from "~/lib/meta";`,
      `export const handle = ${handle};`,
      `export const meta = () => docMeta(handle);`,
    ].join("\n");
    tree.children.unshift({
      type: "mdxjsEsm",
      value,
      data: {
        estree: Parser.parse(value, {
          ecmaVersion: "latest",
          sourceType: "module",
        }),
      },
    } as never);
  };
}

export const mdxOptions: Options = {
  providerImportSource: "~/components/docs/mdx",
  remarkPlugins: [remarkFrontmatter, remarkPageData, remarkGfm],
  rehypePlugins: [
    rehypeSlug,
    rehypeCallouts,
    rehypeExportPage,
    [
      rehypeShiki,
      {
        themes: { light: "github-light", dark: "github-dark" },
        defaultColor: false,
        addLanguageClass: true,
        langs: ["sh", "json", "jsonc", "toml", "text", "rust", "sql"],
        transformers: [transformerMetaHighlight()],
        parseMetaString: (meta: string) => {
          const title = meta.match(/title="([^"]+)"/)?.[1];
          return title ? { "data-title": title } : {};
        },
      },
    ],
  ],
};
