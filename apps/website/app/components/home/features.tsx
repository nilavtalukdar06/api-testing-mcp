import {
  FileJson,
  KeyRound,
  Link2,
  LockKeyhole,
  Minus,
  Plus,
} from "lucide-react";
import { Fragment, type ComponentType, type ReactNode } from "react";
import { Link } from "react-router";
import {
  ClaudeCodeIcon,
  CodexIcon,
  CursorIcon,
  GeminiCliIcon,
  JUnitIcon,
  JsonIcon,
  MarkdownIcon,
  OpenCodeIcon,
  PostmanIcon,
  VSCodeIcon,
  ZedIcon,
} from "~/components/brand-icons";
import { cn } from "~/lib/utils";

type IconType = ComponentType<{ className?: string }>;

const box =
  "flex items-center justify-center border border-line-warm/70 font-mono text-[8px] text-foreground/50";

function Chips({ items }: { items: string[] }) {
  return (
    <div className="flex gap-1 overflow-hidden mask-r-from-75%">
      {items.map((item) => (
        <span key={item} className={cn(box, "h-4.5 shrink-0 px-1.5")}>
          {item}
        </span>
      ))}
    </div>
  );
}

function Chain({
  items,
  more,
}: {
  items: { name: string; art: ReactNode }[];
  more?: string;
}) {
  return (
    <div className="flex items-center">
      {items.map(({ name, art }, index) => (
        <Fragment key={name}>
          {index > 0 && <span className="h-px w-2.5 bg-line-warm/70" />}
          <span title={name} className={cn(box, "size-6")}>
            {art}
          </span>
        </Fragment>
      ))}
      {more && (
        <span
          className={cn(box, "ml-2.5 size-6 border-dashed text-foreground/30")}
        >
          {more}
        </span>
      )}
    </div>
  );
}

function Icons({ icons }: { icons: IconType[] }) {
  return (
    <div className="flex items-center gap-3.5">
      {icons.map((Icon, index) => (
        <Icon key={index} className="size-3.5" />
      ))}
      <span className={cn(box, "size-5 border-dashed text-foreground/30")}>
        +
      </span>
    </div>
  );
}

function Input({
  icon: Icon,
  children,
}: {
  icon: IconType;
  children: ReactNode;
}) {
  return (
    <span className="flex h-5 min-w-0 flex-1 items-center gap-1.5 border border-line-warm/70 px-2 font-mono text-[9px] text-foreground/45">
      <Icon className="size-2 shrink-0" />
      <span className="truncate">{children}</span>
    </span>
  );
}

const mark = (text: string) => <span className="text-[8px]">{text}</span>;

const features = [
  {
    title: "Works with your agent.",
    text: "Claude Code, Codex, Cursor and any client that starts local MCP servers.",
    to: "/docs/integrations/claude-code",
    art: (
      <Icons
        icons={[
          ClaudeCodeIcon,
          CodexIcon,
          CursorIcon,
          VSCodeIcon,
          GeminiCliIcon,
          ZedIcon,
          OpenCodeIcon,
        ]}
      />
    ),
  },
  {
    title: "Reads your spec.",
    text: "OpenAPI 3.x and Swagger 2.0, in JSON or YAML, found for you.",
    to: "/docs/concepts/discovery",
    art: (
      <div className="flex gap-1.5">
        <Input icon={Link2}>/openapi.json</Input>
        <Input icon={FileJson}>/v3/api-docs</Input>
      </div>
    ),
  },
  {
    title: "Handles your auth.",
    text: "Bearer tokens, API keys, basic and OAuth 2.0 client credentials.",
    to: "/docs/concepts/authentication",
    art: (
      <Chain
        items={[
          { name: "Bearer token", art: <LockKeyhole className="size-2.5" /> },
          { name: "API key", art: <KeyRound className="size-2.5" /> },
          { name: "Basic", art: mark("a:b") },
          { name: "OAuth 2.0", art: mark("2.0") },
        ]}
      />
    ),
  },
  {
    title: "Writes the tests.",
    text: "Happy paths, edge cases, security checks and multi-step workflows.",
    to: "/docs/testing/generating-tests",
    art: <Chips items={["happy_path", "edge_case", "security", "workflow"]} />,
  },
  {
    title: "Cleans up after itself.",
    text: "Setup runs first and shares its values. Cleanup runs even after a failure.",
    to: "/docs/testing/setup-and-cleanup",
    art: (
      <div className="flex items-center">
        {["setup", "test", "cleanup"].map((phase, index) => (
          <Fragment key={phase}>
            {index > 0 && <span className="h-px w-2.5 bg-line-warm/70" />}
            <span
              className={cn(
                box,
                "h-6 px-2",
                phase === "cleanup" && "border-dashed",
              )}
            >
              {phase}
            </span>
          </Fragment>
        ))}
      </div>
    ),
  },
  {
    title: "Explains failures.",
    text: "Tells likely API defects from test setup mistakes, with a next step for each.",
    to: "/docs/analysis/failures",
    art: (
      <Chips
        items={["security_gap", "server_error", "validation_gap", "timeout"]}
      />
    ),
  },
  {
    title: "Finds regressions.",
    text: "Compares a run with a saved baseline: statuses, shapes and results.",
    to: "/docs/analysis/regressions",
    art: (
      <div className="flex gap-1.5">
        <Input icon={Minus}>total: number</Input>
        <Input icon={Plus}>total: string</Input>
      </div>
    ),
  },
  {
    title: "Exports anywhere.",
    text: "Postman v2.1 collections, JUnit XML, JSON and Markdown reports.",
    to: "/docs/analysis/reports-and-exports",
    art: (
      <Chain
        items={[
          {
            name: "Postman",
            art: <PostmanIcon className="size-3 text-[#ff6c37]" />,
          },
          {
            name: "JUnit",
            art: <JUnitIcon className="size-3 text-[#25a162]" />,
          },
          { name: "JSON", art: <JsonIcon className="size-3" /> },
          { name: "Markdown", art: <MarkdownIcon className="size-3" /> },
        ]}
      />
    ),
  },
  {
    title: "Keeps secrets secret.",
    text: "Encrypted in the database, and masked in stored requests and results.",
    to: "/docs/operations/security",
    art: (
      <div className="flex gap-1.5">
        <Input icon={LockKeyhole}>Authorization</Input>
        <Input icon={KeyRound}>***</Input>
      </div>
    ),
  },
];

export function Features() {
  return (
    <ul className="grid border-t border-l sm:grid-cols-2 xl:grid-cols-3">
      {features.map(({ title, text, to, art }, index) => (
        <li key={title} className="relative border-r border-b">
          <Link
            to={to}
            className="block h-full p-5 pb-5.25 transition-colors hover:bg-foreground/2.5"
          >
            <span className="block font-mono text-[11px]/[16.5px] tracking-wider text-foreground/30">
              {String(index + 1).padStart(2, "0")}
            </span>
            <h3 className="text-[13px]/[19.5px] font-medium">{title}</h3>
            <p className="mt-1 min-h-[42.25px] text-[13px]/[21.125px] text-muted-foreground">
              {text}
            </p>
            <div aria-hidden className="mt-3 flex h-6 flex-col justify-center">
              {art}
            </div>
          </Link>
          <span
            aria-hidden
            className="absolute right-[-3.5px] -bottom-1.5 z-10 hidden font-mono text-[10px] leading-none text-foreground/40 xl:block xl:[li:nth-child(3n)>&]:hidden"
          >
            +
          </span>
        </li>
      ))}
    </ul>
  );
}
