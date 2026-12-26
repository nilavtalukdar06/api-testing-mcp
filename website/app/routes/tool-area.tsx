import { ChevronRight } from "lucide-react";
import { mdxComponents } from "~/components/docs/mdx";
import { EffectBadge } from "~/components/effect-badge";
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "~/components/ui/collapsible";
import { docMeta } from "~/lib/meta";
import { toolAreas, type Field } from "~/lib/tools.server";
import type { Route } from "./+types/tool-area";

export function loader({ request }: Route.LoaderArgs) {
  const { pathname } = new URL(request.url);
  const area = toolAreas.find(({ slug }) =>
    pathname.includes(`/tools/${slug}`),
  );
  if (!area) throw new Response("Not found", { status: 404 });
  return {
    tools: area.tools,
    page: {
      title: area.title,
      description: area.description,
      toc: area.tools.map(({ name }) => ({ id: name, text: name, depth: 2 })),
    },
  };
}

export const meta: Route.MetaFunction = ({ loaderData }) =>
  loaderData
    ? docMeta({ ...loaderData.page, title: `${loaderData.page.title} tools` })
    : [];

const { h2: Heading, p: Paragraph, code: Code } = mdxComponents;

function FieldList({ fields }: { fields: Field[] }) {
  return (
    <ul>
      {fields.map((field, index) => (
        <li
          key={index}
          className="border-b px-4 py-2.5 last:border-b-0"
          style={{ paddingLeft: 16 + field.depth * 20 }}
        >
          <div className="flex flex-wrap items-baseline gap-x-3 gap-y-1">
            <code className="font-mono text-[13px]">{field.name}</code>
            <span className="font-mono text-xs text-muted-foreground">
              {field.type}
            </span>
            {field.required && (
              <span className="font-mono text-[10px] tracking-wide text-command uppercase">
                required
              </span>
            )}
          </div>
          {field.description && (
            <p className="mt-1 text-sm/6 text-foreground/75">
              {field.description}
            </p>
          )}
          {(field.options.length > 0 || field.default !== undefined) && (
            <p className="mt-1 flex flex-wrap items-center gap-1.5 text-xs text-muted-foreground">
              {field.options.map((option) => (
                <Code key={option}>{option}</Code>
              ))}
              {field.default !== undefined && (
                <span>
                  Default <Code>{field.default}</Code>
                </span>
              )}
            </p>
          )}
        </li>
      ))}
    </ul>
  );
}

export default function ToolAreaPage({ loaderData }: Route.ComponentProps) {
  return loaderData.tools.map((tool) => (
    <section key={tool.name} className="mb-12 first:[&>h2]:mt-0">
      <div className="flex flex-wrap items-center gap-3 [&>h2]:my-0">
        <Heading id={tool.name}>
          <span className="font-mono text-xl">{tool.name}</span>
        </Heading>
        <EffectBadge effect={tool.effect} />
      </div>
      <Paragraph>{tool.description}</Paragraph>
      <div className="border">
        <h3 className="border-b bg-code px-4 py-2 text-sm text-muted-foreground">
          Parameters
        </h3>
        {tool.parameters.length > 0 ? (
          <FieldList fields={tool.parameters} />
        ) : (
          <p className="px-4 py-2.5 text-sm text-foreground/75">None.</p>
        )}
        <Collapsible className="border-t">
          <CollapsibleTrigger className="group flex w-full items-center gap-1.5 bg-code px-4 py-2 text-sm text-muted-foreground transition-colors hover:text-foreground">
            <ChevronRight className="size-3.5 transition-transform group-data-[state=open]:rotate-90" />
            Result
          </CollapsibleTrigger>
          <CollapsibleContent className="border-t">
            <FieldList fields={tool.result} />
          </CollapsibleContent>
        </Collapsible>
      </div>
    </section>
  ));
}
