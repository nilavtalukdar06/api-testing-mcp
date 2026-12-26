import {
  index,
  layout,
  route,
  type RouteConfig,
} from "@react-router/dev/routes";
import { docPages, isToolPage } from "./lib/nav";

export default [
  index("routes/home.tsx"),
  route("tools", "routes/tools.tsx"),
  layout("routes/docs-layout.tsx", [
    ...docPages.map(({ slug }) =>
      isToolPage(slug)
        ? route(`docs/${slug}`, "routes/tool-area.tsx", { id: slug })
        : route(`docs/${slug}`, `content/docs/${slug}.mdx`),
    ),
  ]),
  route("docs/*", "routes/doc-markdown.ts"),
  route("search.json", "routes/search-index.ts"),
  route("llms.txt", "routes/llms.ts"),
  route("*", "routes/not-found.tsx"),
] satisfies RouteConfig;
