import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import mdx from "@mdx-js/rollup";
import { reactRouter } from "@react-router/dev/vite";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig, type Plugin } from "vite";
import { mdxOptions } from "./mdx.config";

const cargo = readFileSync(
  new URL("../server/Cargo.toml", import.meta.url),
  "utf8",
);
const version = cargo.match(/^version = "(.+)"$/m)?.[1];
if (!version) throw new Error("No version found in ../server/Cargo.toml");

function pages(): Plugin {
  const compiler = mdx(mdxOptions) as Plugin & {
    transform: (this: unknown, code: string, id: string) => unknown;
  };
  return {
    ...compiler,
    enforce: "pre",
    transform(code, id) {
      if (id.includes("?raw")) return null;
      return compiler.transform.call(this, code, id) as never;
    },
  };
}

export default defineConfig({
  define: { __SERVER_VERSION__: JSON.stringify(version) },
  plugins: [tailwindcss(), pages(), reactRouter()],
  resolve: { alias: { "~": fileURLToPath(new URL("./app", import.meta.url)) } },
  optimizeDeps: {
    include: [
      "@ai-sdk/react",
      "react-dom/client",
      "react-router/dom",
      "@phosphor-icons/react/dist/ssr",
      "@streamdown/code",
      "ai",
      "class-variance-authority",
      "cmdk",
      "cn",
      "lucide-react",
      "motion/react",
      "nanoid",
      "radix-ui",
      "streamdown",
      "use-stick-to-bottom",
    ],
  },
  server: { fs: { allow: ["../.."] } },
});
