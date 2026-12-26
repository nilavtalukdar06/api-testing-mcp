import { ChevronLeft, ChevronRight } from "lucide-react";
import { useState } from "react";
import { Link, Outlet, useLocation, useMatches } from "react-router";
import { AskAi } from "~/components/docs/ask-ai";
import { PageActions } from "~/components/docs/page-actions";
import { SearchDialog } from "~/components/docs/search";
import { Sidebar, SidebarContent } from "~/components/docs/sidebar";
import { Toc, type TocItem } from "~/components/docs/toc";
import { MobileHeader, TopNav } from "~/components/top-nav";
import { chatApi } from "~/lib/chat";
import { docPages } from "~/lib/nav";

type PageInfo = { title: string; description: string; toc: TocItem[] };

function usePageInfo() {
  const match = useMatches().at(-1);
  const loaded = match?.loaderData as { page?: PageInfo } | undefined;
  return loaded?.page ?? (match?.handle as PageInfo);
}

function Pager({ slug }: { slug: string }) {
  const index = docPages.findIndex((page) => page.slug === slug);
  const previous = docPages[index - 1];
  const next = docPages[index + 1];
  return (
    <nav
      aria-label="Previous and next page"
      className="mt-16 grid border sm:grid-cols-2"
    >
      {previous ? (
        <Link
          to={`/docs/${previous.slug}`}
          className="group border-b p-4 transition-colors hover:bg-foreground/3 sm:border-r sm:border-b-0"
        >
          <span className="flex items-center gap-1 text-xs text-muted-foreground">
            <ChevronLeft className="size-3" /> {previous.group}
          </span>
          <span className="mt-1 block text-sm font-medium">
            {previous.title}
          </span>
        </Link>
      ) : (
        <span className="hidden border-r sm:block" />
      )}
      {next && (
        <Link
          to={`/docs/${next.slug}`}
          className="group p-4 text-right transition-colors hover:bg-foreground/3"
        >
          <span className="flex items-center justify-end gap-1 text-xs text-muted-foreground">
            {next.group} <ChevronRight className="size-3" />
          </span>
          <span className="mt-1 block text-sm font-medium">{next.title}</span>
        </Link>
      )}
    </nav>
  );
}

export default function DocsLayout() {
  const slug = useLocation().pathname.replace(/^\/docs\/|\/$/g, "");
  const page = usePageInfo();
  const [searching, setSearching] = useState(false);

  return (
    <div className="lg:flex">
      <MobileHeader>
        {(close) => (
          <div className="pb-8">
            <SidebarContent
              slug={slug}
              onNavigate={close}
              onSearch={() => {
                close();
                setSearching(true);
              }}
            />
          </div>
        )}
      </MobileHeader>
      <Sidebar slug={slug} onSearch={() => setSearching(true)} />
      <div className="min-w-0 flex-1">
        <TopNav className="sticky top-0 z-30 border-line" />
        <div className="flex">
          <main className="min-w-0 flex-1 px-4 pt-8 pb-24 lg:px-8 lg:pt-[54.5px]">
            <header className="flex flex-col-reverse items-start justify-between gap-3 sm:flex-row">
              <h1 className="text-[28px]/[42px] font-semibold">{page.title}</h1>
              <div className="sm:pt-1">
                <PageActions slug={slug} />
              </div>
            </header>
            <p className="mt-2 text-lg/7 text-muted-foreground">
              {page.description}
            </p>
            <article className="mt-8 *:first:mt-0">
              <Outlet />
            </article>
            <Pager slug={slug} />
          </main>
          <aside className="hidden w-70 shrink-0 xl:block">
            <div className="sticky top-11.25 max-h-[calc(100dvh-45px)] scrollbar-none overflow-y-auto pt-[62.5px] pr-4 pb-20 pl-8.5">
              <Toc key={slug} items={page.toc} />
            </div>
          </aside>
        </div>
      </div>
      <SearchDialog open={searching} onOpenChange={setSearching} />
      {chatApi && <AskAi />}
    </div>
  );
}
