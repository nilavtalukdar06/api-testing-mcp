import { ArrowLeftRight, ArrowRight, ArrowUpRight, Server } from "lucide-react";
import type { ReactNode } from "react";
import { Link } from "react-router";
import {
  ClaudeCodeIcon,
  CodexIcon,
  CursorIcon,
  SqliteIcon,
} from "~/components/brand-icons";
import { DocIcon } from "~/components/docs/icons";
import { LogoMark } from "~/components/logo";
import { integrations } from "~/lib/nav";
import { site } from "~/lib/site";
import { cn } from "~/lib/utils";

const lead = "max-w-2xl text-[15px]/[24.4px] text-foreground/80";

function Node({
  icon,
  title,
  text,
  className,
}: {
  icon: ReactNode;
  title: string;
  text: string;
  className?: string;
}) {
  return (
    <div
      className={cn(
        "flex flex-1 flex-col items-center border bg-background px-4 py-5 text-center",
        className,
      )}
    >
      <div className="flex h-5 items-center gap-2.5">{icon}</div>
      <p className="mt-3 text-[13px] font-medium">{title}</p>
      <p className="mt-0.5 text-xs text-muted-foreground">{text}</p>
    </div>
  );
}

function Wire({ label }: { label: string }) {
  return (
    <div className="flex items-center justify-center gap-2 py-2 font-mono text-[10px] text-muted-foreground sm:w-24 sm:flex-col sm:gap-1 sm:py-0">
      {label}
      <ArrowLeftRight
        aria-hidden
        className="size-3.5 rotate-90 sm:rotate-0"
        strokeWidth={1.5}
      />
    </div>
  );
}

export function HowItWorks() {
  return (
    <>
      <p className={lead}>
        Your agent starts the server when it needs it and talks to it over
        standard input and output. It is one Rust program with a database file.{" "}
        <strong className="font-medium text-foreground">
          It opens no network port.
        </strong>
      </p>
      <div className="mt-6 border border-line-strong bg-code p-5 sm:p-8">
        <div className="flex flex-col sm:flex-row">
          <Node
            icon={
              <>
                <ClaudeCodeIcon className="size-4.5" />
                <CodexIcon className="size-4" />
                <CursorIcon className="size-4" />
              </>
            }
            title="Your agent"
            text="Any MCP client"
          />
          <Wire label="stdio" />
          <Node
            icon={<LogoMark className="size-4.5" />}
            title="api-testing-mcp"
            text="53 tools"
            className="border-foreground/30"
          />
          <Wire label="HTTP" />
          <Node
            icon={<Server className="size-4.5" strokeWidth={1.5} />}
            title="Your API"
            text="Local or staging"
          />
        </div>
        <div className="mx-auto hidden h-6 w-px bg-foreground/25 sm:block" />
        <div className="mx-auto mt-4 flex w-fit items-center gap-2.5 border bg-background px-4 py-2.5 text-xs text-muted-foreground sm:mt-0">
          <SqliteIcon className="size-3.5" />
          <span>
            <span className="sm:hidden">The server keeps its data in </span>
            SQLite
            <span className="hidden sm:inline">
              : suites, runs, encrypted secrets
            </span>
          </span>
        </div>
      </div>
    </>
  );
}

const session = [
  {
    say: "Register my API at http://localhost:8000 as “shop”, with a development environment.",
    tools: ["register_api", "register_environment"],
  },
  { say: "Discover its endpoints.", tools: ["discover_api", "list_endpoints"] },
  {
    say: "Generate happy path, edge case and security tests for the orders endpoints, and save them as “orders”.",
    tools: ["generate_test_cases", "save_test_suite"],
  },
  {
    say: "Run the suite and explain any failures.",
    tools: ["run_test_suite", "analyze_failure"],
  },
  { say: "Save this run as a baseline.", tools: ["create_baseline"] },
  {
    say: "I changed the orders API. Run it again and tell me what regressed.",
    tools: ["run_test_suite", "detect_regressions"],
  },
];

export function Session() {
  return (
    <>
      <p className={lead}>You ask in plain words. The agent picks the tools.</p>
      <ol className="mt-6 border border-line-strong">
        {session.map(({ say, tools }, index) => (
          <li
            key={say}
            className="grid gap-x-6 gap-y-2.5 border-b px-5 py-4 last:border-b-0 sm:grid-cols-[1.25rem_1fr_auto] sm:items-baseline"
          >
            <span
              aria-hidden
              className="hidden font-mono text-[11px] text-foreground/30 sm:block"
            >
              {String(index + 1).padStart(2, "0")}
            </span>
            <p className="text-sm/6 text-foreground/90">{say}</p>
            <p className="flex flex-wrap gap-1.5 sm:justify-end">
              {tools.map((tool) => (
                <span
                  key={tool}
                  className="border bg-code px-1.5 py-0.5 font-mono text-[10px] text-muted-foreground"
                >
                  {tool}
                </span>
              ))}
            </p>
          </li>
        ))}
      </ol>
    </>
  );
}

const causes = [
  {
    category: "security_gap",
    severity: "critical",
    defect: true,
    evidence: "rejected without credentials: status in [401, 403], got 200",
  },
  {
    category: "server_error",
    severity: "high",
    defect: true,
    evidence: "body.note: wrong type: status in [400, 422], got 500",
  },
  {
    category: "validation_gap",
    severity: "medium",
    defect: true,
    evidence: "body.quantity: below minimum: status in [400, 422], got 201",
  },
  {
    category: "missing_variable",
    severity: "low",
    defect: false,
    evidence: "Unknown variable {{product_id}}",
  },
];

export function FailureExample() {
  return (
    <>
      <p className={lead}>
        A red test is not always a bug.{" "}
        <code className="font-mono text-[13px]">analyze_failure</code> groups
        what failed by probable cause, and says which groups point at{" "}
        <strong className="font-medium text-foreground">your API</strong> and
        which at{" "}
        <strong className="font-medium text-foreground">the test setup</strong>.
      </p>
      <figure className="mt-6 border border-line-strong">
        <figcaption className="flex justify-between border-b bg-code px-5 py-2.5 font-mono text-[11px] text-muted-foreground">
          <span>analyze_failure</span>
          <span>example</span>
        </figcaption>
        <ul>
          {causes.map(({ category, severity, defect, evidence }) => (
            <li
              key={category}
              className="grid gap-x-6 gap-y-1 border-b px-5 py-3 last:border-b-0 sm:grid-cols-[9rem_5rem_1fr_auto] sm:items-baseline"
            >
              <span className="font-mono text-xs">{category}</span>
              <span
                className={cn(
                  "font-mono text-[11px]",
                  severity === "critical"
                    ? "text-destructive"
                    : "text-muted-foreground",
                )}
              >
                {severity}
              </span>
              <span className="font-mono text-[11px]/5 text-muted-foreground">
                {evidence}
              </span>
              <span
                className={cn(
                  "text-xs",
                  defect ? "text-foreground" : "text-muted-foreground",
                )}
              >
                {defect ? "Likely your API" : "Test setup"}
              </span>
            </li>
          ))}
        </ul>
      </figure>
      <Link
        to="/docs/analysis/failures"
        className="mt-4 inline-flex items-center gap-1.5 text-sm text-muted-foreground transition-colors hover:text-foreground"
      >
        All 13 causes <ArrowRight className="size-3.5" />
      </Link>
    </>
  );
}

export function Integrations() {
  return (
    <>
      <p className={lead}>
        Claude Code and Codex have plugins that configure the server for you.
        Every other client takes a few lines of configuration.
      </p>
      <ul className="mt-6 grid grid-cols-2 border-t border-l sm:grid-cols-3">
        {integrations.map(({ slug, title, icon }, index) => (
          <li key={slug} className="border-r border-b">
            <Link
              to={`/docs/${slug}`}
              className="group flex h-full items-center gap-3 px-5 py-4 transition-colors hover:bg-foreground/2.5"
            >
              <DocIcon name={icon} className="size-5 shrink-0" />
              <span>
                <span className="block text-[13px] font-medium">{title}</span>
                <span className="block text-xs text-muted-foreground">
                  {index < 2 ? "Plugin or MCP" : "MCP config"}
                </span>
              </span>
              <ArrowUpRight
                aria-hidden
                className="ml-auto size-3.5 text-muted-foreground opacity-0 transition-opacity group-hover:opacity-100"
              />
            </Link>
          </li>
        ))}
      </ul>
    </>
  );
}

const footer = [
  {
    title: "Docs",
    links: [
      ["Installation", "/docs/installation"],
      ["Quick Start", "/docs/quick-start"],
      ["Configuration", "/docs/operations/configuration"],
    ],
  },
  {
    title: "Testing",
    links: [
      ["Generating Tests", "/docs/testing/generating-tests"],
      ["Assertions", "/docs/testing/assertions"],
      ["Regressions", "/docs/analysis/regressions"],
    ],
  },
  {
    title: "Project",
    links: [
      ["All 53 Tools", "/tools"],
      ["Contributing", "/docs/project/contributing"],
      ["Issues", site.issues],
    ],
  },
];

export function Footer() {
  return (
    <footer className="grid grid-cols-2 gap-8 border-t border-line-strong px-4 py-10 sm:grid-cols-4 lg:px-8">
      <div>
        <LogoMark className="size-5" />
        <p className="mt-3 font-mono text-[11px] text-muted-foreground">
          v{site.version}
        </p>
      </div>
      {footer.map(({ title, links }) => (
        <div key={title}>
          <h2 className="font-mono text-[11px] tracking-wider text-muted-foreground uppercase">
            {title}
          </h2>
          <ul className="mt-3 space-y-2 text-[13px]">
            {links.map(([label, to]) => (
              <li key={to}>
                <Link
                  to={to}
                  className="text-foreground/80 transition-colors hover:text-foreground"
                >
                  {label}
                </Link>
              </li>
            ))}
          </ul>
        </div>
      ))}
    </footer>
  );
}
