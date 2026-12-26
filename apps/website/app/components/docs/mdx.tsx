import { Info, Lightbulb, TriangleAlert } from "lucide-react";
import {
  Children,
  isValidElement,
  useRef,
  type ComponentProps,
  type ReactNode,
} from "react";
import { Link } from "react-router";
import {
  ClaudeCodeIcon,
  CodexIcon,
  DockerIcon,
  JsonIcon,
  RustIcon,
} from "~/components/brand-icons";
import { CopyButton } from "~/components/copy-button";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "~/components/ui/tabs";
import { cn } from "~/lib/utils";
import { FileText, Terminal } from "lucide-react";

const languageNames: Record<string, string> = {
  sh: "Terminal",
  json: "JSON",
  jsonc: "JSON",
  toml: "TOML",
  text: "Text",
  rust: "Rust",
  sql: "SQL",
};

function FileIcon({
  language,
  className,
}: {
  language: string;
  className: string;
}) {
  if (language === "sh")
    return <Terminal className={className} strokeWidth={1.75} />;
  if (language.startsWith("json")) return <JsonIcon className={className} />;
  return <FileText className={className} strokeWidth={1.75} />;
}

type PreProps = ComponentProps<"pre"> & { "data-title"?: string };

function Pre({
  children,
  className,
  "data-title": title,
  style: _style,
  ...props
}: PreProps) {
  const ref = useRef<HTMLPreElement>(null);
  const code = Children.toArray(children).find((child) =>
    isValidElement(child),
  );
  const classes = isValidElement<{ className?: string }>(code)
    ? code.props.className
    : "";
  const language = classes?.match(/language-(\w+)/)?.[1] ?? "text";
  return (
    <figure className="my-5 border bg-code">
      <figcaption className="flex h-9.5 items-center gap-2 border-b pr-2 pl-4 text-sm text-muted-foreground">
        <FileIcon language={language} className="size-3.5" />
        <span className="truncate">{title ?? languageNames[language]}</span>
        <CopyButton
          text={() => ref.current?.textContent ?? ""}
          label="Copy code"
          className="ml-auto size-7"
        />
      </figcaption>
      <pre
        {...props}
        ref={ref}
        className={cn(
          className,
          "overflow-x-auto py-3.5 font-mono text-[13px]/[18.57px]",
        )}
      >
        {children}
      </pre>
    </figure>
  );
}

const callouts = {
  note: { icon: Info, label: "Note" },
  tip: { icon: Lightbulb, label: "Tip" },
  warning: { icon: TriangleAlert, label: "Warning" },
};

type QuoteProps = ComponentProps<"blockquote"> & {
  "data-callout"?: keyof typeof callouts;
};

function Quote({ children, "data-callout": kind, ...props }: QuoteProps) {
  if (!kind) {
    return (
      <blockquote
        {...props}
        className="my-5 border-l-2 border-foreground/40 pl-4 text-foreground/80"
      >
        {children}
      </blockquote>
    );
  }
  const { icon: Icon, label } = callouts[kind];
  return (
    <aside className="my-6 border border-line-warm hatch">
      <div className="flex gap-3 bg-background/70 px-4 py-3.5">
        <Icon
          aria-label={label}
          className="mt-1 size-4 shrink-0 text-foreground/70"
          strokeWidth={1.75}
        />
        <div className="min-w-0 text-[15px]/6 [&>p]:my-0 [&>p]:text-[15px]/6">
          {children}
        </div>
      </div>
    </aside>
  );
}

function Anchor({ href = "", ...props }: ComponentProps<"a">) {
  const className =
    "font-medium text-foreground underline decoration-1 underline-offset-4 transition-colors hover:decoration-2";
  if (href.startsWith("/"))
    return <Link to={href} className={className} {...props} />;
  const external = href.startsWith("http");
  return (
    <a
      href={href}
      className={className}
      {...(external && { target: "_blank", rel: "noreferrer" })}
      {...props}
    />
  );
}

function heading(Tag: "h2" | "h3" | "h4", className: string) {
  return function Heading({ id, children }: ComponentProps<"h2">) {
    return (
      <Tag id={id} className={cn("group font-semibold", className)}>
        <a href={`#${id}`}>
          {children}
          <span
            aria-hidden
            className="ml-2 text-muted-foreground opacity-0 group-hover:opacity-100"
          >
            #
          </span>
        </a>
      </Tag>
    );
  };
}

const variants = {
  docker: { label: "Docker", icon: DockerIcon },
  native: { label: "Native binary", icon: RustIcon },
  claude: { label: "Claude Code", icon: ClaudeCodeIcon },
  codex: { label: "Codex", icon: CodexIcon },
};
type Variant = keyof typeof variants;

export function Variants({ children }: { children: ReactNode }) {
  const panels = Children.toArray(children).filter((child) =>
    isValidElement<{ of: Variant; children: ReactNode }>(child),
  );
  return (
    <Tabs defaultValue={panels[0].props.of} className="my-5 gap-0">
      <TabsList
        variant="line"
        className="h-9.5! w-full justify-start gap-6 border-b p-0"
      >
        {panels.map(({ props }) => {
          const { label, icon: Icon } = variants[props.of];
          return (
            <TabsTrigger
              key={props.of}
              value={props.of}
              className="h-full flex-none gap-2 px-0 font-normal text-foreground/50 after:-bottom-px! after:h-0.5!"
            >
              <Icon className="size-3.5" />
              {label}
            </TabsTrigger>
          );
        })}
      </TabsList>
      {panels.map(({ props }) => (
        <TabsContent key={props.of} value={props.of}>
          {props.children}
        </TabsContent>
      ))}
    </Tabs>
  );
}

export function Variant({ children }: { of: Variant; children: ReactNode }) {
  return children;
}

export const mdxComponents = {
  h2: heading("h2", "mt-12 mb-6 text-2xl/8"),
  h3: heading("h3", "mt-8 mb-4 text-xl/8"),
  h4: heading("h4", "mt-6 mb-3 text-base/7"),
  p: (props: ComponentProps<"p">) => (
    <p className="my-5 text-base/7 text-foreground/90" {...props} />
  ),
  ul: (props: ComponentProps<"ul">) => (
    <ul
      className="my-5 list-none text-base/7 [&>li]:relative [&>li]:ml-4 [&>li]:before:absolute [&>li]:before:top-2.75 [&>li]:before:-left-3.5 [&>li]:before:size-1.5 [&>li]:before:rounded-full [&>li]:before:bg-foreground/60"
      {...props}
    />
  ),
  ol: (props: ComponentProps<"ol">) => (
    <ol
      className="my-5 ml-5 list-decimal text-base/7 marker:font-mono marker:text-sm marker:text-muted-foreground [&>li]:pl-1.5"
      {...props}
    />
  ),
  li: (props: ComponentProps<"li">) => (
    <li className="my-2 text-foreground/90 [&>ul]:my-2" {...props} />
  ),
  strong: (props: ComponentProps<"strong">) => (
    <strong className="font-medium text-foreground" {...props} />
  ),
  a: Anchor,
  hr: () => <hr className="my-10" />,
  code: ({ className, ...props }: ComponentProps<"code">) => (
    <code
      className={cn(
        className ??
          "border bg-muted px-1 py-0.5 font-mono text-[0.85em] wrap-anywhere text-foreground",
      )}
      {...props}
    />
  ),
  pre: Pre,
  blockquote: Quote,
  table: (props: ComponentProps<"table">) => (
    <div className="my-6 overflow-x-auto border">
      <table className="w-full text-left text-sm/6" {...props} />
    </div>
  ),
  th: (props: ComponentProps<"th">) => (
    <th
      className="border-b bg-code px-4 py-2 font-medium whitespace-nowrap"
      {...props}
    />
  ),
  td: (props: ComponentProps<"td">) => (
    <td
      className="border-b px-4 py-2.5 align-top text-foreground/80 [tr:last-child>&]:border-b-0"
      {...props}
    />
  ),
  Variants,
  Variant,
};

export const useMDXComponents = () => mdxComponents;
