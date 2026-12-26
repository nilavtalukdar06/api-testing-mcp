import { copyFile } from "node:fs/promises";
import { join } from "node:path";
import type { Config } from "@react-router/dev/config";
import { docPages } from "./app/lib/nav";

export default {
  ssr: false,
  prerender: [
    "/",
    "/tools",
    "/404",
    "/search.json",
    "/llms.txt",
    ...docPages.flatMap(({ slug }) => [`/docs/${slug}`, `/docs/${slug}.md`]),
  ],
  async buildEnd({ reactRouterConfig }) {
    const client = join(reactRouterConfig.buildDirectory, "client");
    await copyFile(join(client, "404/index.html"), join(client, "404.html"));
  },
} satisfies Config;
