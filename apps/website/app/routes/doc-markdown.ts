import { pageMarkdown } from "~/lib/content.server";
import type { Route } from "./+types/doc-markdown";

export function loader({ params }: Route.LoaderArgs) {
  const slug = params["*"].match(/^(.+)\.md$/)?.[1];
  const markdown = slug && pageMarkdown(slug);
  if (!markdown) throw new Response("Not found", { status: 404 });
  return new Response(markdown, {
    headers: { "Content-Type": "text/markdown; charset=utf-8" },
  });
}
