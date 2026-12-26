import { Check, ChevronDown, Copy } from "lucide-react";
import {
  ClaudeIcon,
  GitHubIcon,
  MarkdownIcon,
  OpenAIIcon,
} from "~/components/brand-icons";
import { useCopy } from "~/components/copy-button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "~/components/ui/dropdown-menu";
import { askUrl } from "~/lib/ask";
import { isToolPage } from "~/lib/nav";
import { site } from "~/lib/site";
import { cn } from "~/lib/utils";

const action =
  "flex h-5 items-center gap-1.5 text-[11px] uppercase tracking-wider text-foreground/60 transition-colors hover:text-foreground";

function open(url: string) {
  window.open(url, "_blank", "noopener,noreferrer");
}

export function PageActions({ slug }: { slug: string }) {
  const { copied, copy } = useCopy();
  const markdown = `/docs/${slug}.md`;
  const source = isToolPage(slug)
    ? `${site.repo}/blob/main/apps/server/tests/data/tools.json`
    : `${site.repo}/blob/main/apps/website/app/content/docs/${slug}.mdx`;

  async function copyPage() {
    const response = await fetch(markdown);
    if (response.ok) await copy(await response.text());
  }

  const items = [
    { title: "Markdown", icon: MarkdownIcon, run: () => open(markdown) },
    {
      title: "Claude",
      icon: ClaudeIcon,
      run: () => open(askUrl("claude", slug)),
    },
    {
      title: "ChatGPT",
      icon: OpenAIIcon,
      run: () => open(askUrl("chatgpt", slug)),
    },
    { title: "GitHub", icon: GitHubIcon, run: () => open(source) },
  ];

  return (
    <div className="flex shrink-0 items-center gap-6.5">
      <button type="button" onClick={copyPage} className={action}>
        {copied ? (
          <Check aria-hidden className="size-3" />
        ) : (
          <Copy aria-hidden className="size-3" strokeWidth={1.75} />
        )}
        <span aria-live="polite">{copied ? "Copied" : "Copy MD"}</span>
      </button>
      <DropdownMenu modal={false}>
        <DropdownMenuTrigger className={cn(action, "gap-2 pr-1.5")}>
          Open in
          <ChevronDown aria-hidden className="size-3" />
        </DropdownMenuTrigger>
        <DropdownMenuContent
          align="end"
          className="w-40 p-0 shadow-none ring-line-warm"
        >
          {items.map(({ title, icon: Icon, run }) => (
            <DropdownMenuItem
              key={title}
              onSelect={run}
              className="h-9 cursor-pointer gap-2.5 px-3 text-muted-foreground"
            >
              <Icon className="size-3.5" />
              {title}
            </DropdownMenuItem>
          ))}
        </DropdownMenuContent>
      </DropdownMenu>
    </div>
  );
}
