import { Search } from "lucide-react";
import { useState } from "react";
import { Link } from "react-router";
import { EffectBadge } from "~/components/effect-badge";
import { Footer } from "~/components/home/sections";
import {
  HeroButtons,
  SectionHeading,
  SplitLayout,
} from "~/components/split-layout";
import { pageMeta } from "~/lib/meta";
import { site } from "~/lib/site";
import { toolAreas, toolCount } from "~/lib/tools.server";
import type { Route } from "./+types/tools";

export function loader() {
  return {
    count: toolCount,
    areas: toolAreas.map(({ slug, title, tools }) => ({
      slug,
      title,
      tools: tools.map(({ name, description, effect }) => ({
        name,
        description,
        effect,
      })),
    })),
  };
}

export const meta = () =>
  pageMeta(
    `Tools | ${site.name}`,
    "Every tool the server gives your agent, and what each one does to your API.",
  );

export default function Tools({
  loaderData: { areas, count },
}: Route.ComponentProps) {
  const [query, setQuery] = useState("");
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const matching = areas
    .map((area) => ({
      ...area,
      tools: area.tools.filter(({ name, description }) => {
        const text =
          `${name} ${name.replaceAll("_", " ")} ${description}`.toLowerCase();
        return words.every((word) => text.includes(word));
      }),
    }))
    .filter(({ tools }) => tools.length > 0);

  return (
    <SplitLayout
      hero={
        <>
          <h1 className="mb-5.5 text-[28px]/9 tracking-tight text-foreground/90 sm:text-4xl/[45px]">
            {count} tools, from first
            <br />
            request to regression
          </h1>
          <HeroButtons
            primary={{ title: "Reference", to: "/docs/tools/apis" }}
            secondary={{ title: "Install", to: "/docs/installation" }}
          />
        </>
      }
    >
      <div className="px-4 pt-8 pb-20 lg:px-8 lg:pt-[34.5px]">
        <SectionHeading mono>TOOLS</SectionHeading>
        <p className="mt-5 text-[15px]/[24.4px] text-foreground/80">
          Each tool says what it can do.{" "}
          <strong className="font-medium text-foreground">
            Read-only tools
          </strong>{" "}
          are safe to allow in advance. Tools marked{" "}
          <strong className="font-medium text-foreground">
            sends requests
          </strong>{" "}
          can change data in your API.
        </p>
        <label className="mt-8 flex h-11 items-center gap-3 border border-line-strong bg-code px-4 focus-within:border-foreground/40">
          <Search aria-hidden className="size-3.5 text-foreground/50" />
          <span className="sr-only">Filter tools</span>
          <input
            type="search"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder="Filter by name or purpose"
            className="h-full flex-1 bg-transparent text-sm outline-none placeholder:text-foreground/50"
          />
        </label>
        {matching.map((area) => (
          <section key={area.slug} className="mt-10">
            <SectionHeading id={area.slug}>{area.title}</SectionHeading>
            <ul className="mt-4 border border-line-strong">
              {area.tools.map((tool) => (
                <li key={tool.name} className="border-b last:border-b-0">
                  <Link
                    to={`/docs/tools/${area.slug}#${tool.name}`}
                    className="block px-5 py-3.5 transition-colors hover:bg-foreground/2.5"
                  >
                    <span className="flex flex-wrap items-center justify-between gap-2">
                      <span className="font-mono text-[13px]">{tool.name}</span>
                      <EffectBadge effect={tool.effect} />
                    </span>
                    <span className="mt-1 block text-[13px]/5 text-muted-foreground">
                      {tool.description}
                    </span>
                  </Link>
                </li>
              ))}
            </ul>
          </section>
        ))}
        {matching.length === 0 && (
          <p className="mt-10 text-sm text-muted-foreground">
            No tool matches “{query}”.
          </p>
        )}
      </div>
      <Footer />
    </SplitLayout>
  );
}
