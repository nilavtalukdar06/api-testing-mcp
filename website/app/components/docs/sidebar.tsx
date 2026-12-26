import { ChevronDown, ChevronsUpDown, Search } from "lucide-react";
import { useEffect, useState } from "react";
import { Link } from "react-router";
import { GitHubIcon } from "~/components/brand-icons";
import { DocIcon } from "~/components/docs/icons";
import { Logo } from "~/components/logo";
import { ThemeToggle } from "~/components/theme-toggle";
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "~/components/ui/collapsible";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "~/components/ui/dropdown-menu";
import { docGroups } from "~/lib/nav";
import { site } from "~/lib/site";
import { cn } from "~/lib/utils";

function VersionMenu() {
  return (
    <DropdownMenu modal={false}>
      <DropdownMenuTrigger className="flex h-14.25 w-full items-center justify-between border-b border-line px-4 text-left text-sm/5">
        <span>
          <span className="block font-medium">Latest Version</span>
          <span className="block text-foreground/60">{site.version}</span>
        </span>
        <ChevronsUpDown
          aria-hidden
          className="size-4 text-foreground/70"
          strokeWidth={1.75}
        />
      </DropdownMenuTrigger>
      <DropdownMenuContent
        sideOffset={0}
        className="p-0 shadow-none ring-line-warm"
      >
        <DropdownMenuItem asChild className="h-9 cursor-pointer px-4">
          <Link to="/docs/project/changelog">Changelog</Link>
        </DropdownMenuItem>
        <DropdownMenuItem asChild className="h-9 cursor-pointer px-4">
          <Link to="/docs/installation#updating">How to update</Link>
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

export function SidebarContent({
  slug,
  onSearch,
  onNavigate,
}: {
  slug: string;
  onSearch: () => void;
  onNavigate?: () => void;
}) {
  const current = docGroups.find((group) =>
    group.pages.some((page) => page.slug === slug),
  )?.title;
  const [open, setOpen] = useState(current);
  useEffect(() => setOpen(current), [current]);

  return (
    <>
      <VersionMenu />
      <button
        type="button"
        onClick={onSearch}
        className="flex h-[40.5px] w-full shrink-0 items-center gap-2.5 border-b border-line pr-4 pl-4.5 text-sm text-foreground/55 transition-colors hover:text-foreground"
      >
        <Search aria-hidden className="size-3" strokeWidth={2} />
        Search
        <kbd className="ml-auto border border-line-strong px-1.5 py-[2.5px] font-mono text-[10px] tracking-widest text-foreground/40">
          ⌘K
        </kbd>
      </button>
      <nav aria-label="Documentation">
        {docGroups.map((group) => {
          const isOpen = open === group.title;
          return (
            <Collapsible
              key={group.title}
              open={isOpen}
              onOpenChange={(next) => setOpen(next ? group.title : undefined)}
            >
              <CollapsibleTrigger
                className={cn(
                  "flex h-10.25 w-full items-center border-b border-line pr-4.25 pl-4.25 text-sm font-medium transition-colors hover:text-foreground",
                  isOpen
                    ? "border-line-strong bg-linear-to-b from-transparent to-foreground/[0.035]"
                    : "text-foreground/70",
                )}
              >
                <DocIcon name={group.icon} className="mr-2.5 size-3.75" />
                {group.title}
                <ChevronDown
                  aria-hidden
                  strokeWidth={1.75}
                  className={cn(
                    "ml-auto size-3.5 transition-transform",
                    isOpen && "rotate-180",
                  )}
                />
              </CollapsibleTrigger>
              <CollapsibleContent className="pb-1">
                {group.pages.map((page) => {
                  const active = page.slug === slug;
                  return (
                    <Link
                      key={page.slug}
                      to={`/docs/${page.slug}`}
                      onClick={onNavigate}
                      aria-current={active ? "page" : undefined}
                      className={cn(
                        "flex h-7 items-center gap-3.5 pl-4.75 text-sm transition-colors hover:text-foreground",
                        active ? "bg-foreground/6" : "text-foreground/65",
                      )}
                    >
                      <DocIcon
                        name={page.icon}
                        className="size-3.25 shrink-0"
                      />
                      {page.title}
                    </Link>
                  );
                })}
              </CollapsibleContent>
            </Collapsible>
          );
        })}
      </nav>
    </>
  );
}

export function Sidebar(props: { slug: string; onSearch: () => void }) {
  return (
    <aside className="sticky top-0 hidden h-dvh w-75 shrink-0 flex-col border-r border-line lg:flex">
      <div className="flex h-11.25 shrink-0 items-center border-b border-line pl-4">
        <Logo />
      </div>
      <div className="flex-1 scrollbar-none overflow-y-auto">
        <SidebarContent {...props} />
      </div>
      <div className="flex h-13.25 shrink-0 items-center justify-between border-t border-line px-4">
        <a
          href={site.repo}
          target="_blank"
          rel="noreferrer"
          aria-label="GitHub"
        >
          <GitHubIcon className="size-4 text-foreground/40 transition-colors hover:text-foreground" />
        </a>
        <ThemeToggle className="-mr-1" />
      </div>
    </aside>
  );
}
