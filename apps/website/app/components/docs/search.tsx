import { useEffect, useMemo, useState } from "react";
import { useNavigate } from "react-router";
import {
  Command,
  CommandDialog,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
} from "~/components/ui/command";
import { DocIcon } from "~/components/docs/icons";
import type { SearchEntry } from "~/lib/content.server";
import { docPages } from "~/lib/nav";
import { useShortcut } from "~/lib/shortcut";

const MAX_RESULTS = 24;

function search(entries: SearchEntry[], query: string) {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  return entries
    .map((entry) => {
      const title = entry.title.toLowerCase();
      const all = `${title} ${entry.page} ${entry.text}`.toLowerCase();
      if (!words.every((word) => all.includes(word)))
        return { entry, score: 0 };
      const inTitle = words.filter((word) => title.includes(word)).length;
      const exact = title === words.join(" ") ? 4 : 0;
      return { entry, score: 1 + inTitle * 2 + exact };
    })
    .filter(({ score }) => score > 0)
    .sort((a, b) => b.score - a.score)
    .slice(0, MAX_RESULTS)
    .map(({ entry }) => entry);
}

export function SearchDialog({
  open,
  onOpenChange,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const navigate = useNavigate();
  const [query, setQuery] = useState("");
  const [entries, setEntries] = useState<SearchEntry[]>([]);
  const [failed, setFailed] = useState(false);
  useShortcut("k", () => onOpenChange(!open));

  useEffect(() => {
    if (!open || entries.length > 0) return;
    setFailed(false);
    fetch("/search.json")
      .then((response) => {
        if (!response.ok) throw new Error(response.statusText);
        return response.json();
      })
      .then(setEntries)
      .catch(() => setFailed(true));
  }, [open, entries.length]);

  const results = useMemo(() => search(entries, query), [entries, query]);

  function go(to: string) {
    onOpenChange(false);
    setQuery("");
    navigate(to);
  }

  return (
    <CommandDialog
      open={open}
      onOpenChange={onOpenChange}
      title="Search the docs"
      description="Find a page, a section or a tool"
      className="ring-line-warm sm:max-w-xl"
    >
      <Command shouldFilter={false} className="p-0">
        <CommandInput
          value={query}
          onValueChange={setQuery}
          placeholder="Search pages, sections and tools"
        />
        <CommandList className="max-h-96">
          {query.trim() ? (
            <>
              <CommandEmpty>
                {failed
                  ? "Search could not load. Reload the page to try again."
                  : "No results."}
              </CommandEmpty>
              <CommandGroup>
                {results.map((entry) => (
                  <CommandItem
                    key={entry.to}
                    value={entry.to}
                    onSelect={() => go(entry.to)}
                    className="flex-col items-start gap-0.5 px-3 py-2 [&>svg]:hidden"
                  >
                    <span
                      className={entry.isTool ? "font-mono text-[13px]" : ""}
                    >
                      {entry.title}
                    </span>
                    <span className="line-clamp-1 text-xs text-muted-foreground">
                      {entry.page === entry.title
                        ? entry.text
                        : `${entry.page} · ${entry.text}`}
                    </span>
                  </CommandItem>
                ))}
              </CommandGroup>
            </>
          ) : (
            <CommandGroup heading="Pages">
              {docPages.map((page) => (
                <CommandItem
                  key={page.slug}
                  value={page.slug}
                  onSelect={() => go(`/docs/${page.slug}`)}
                  className="gap-3 px-3 py-2"
                >
                  <DocIcon
                    name={page.icon}
                    className="size-3.5 text-muted-foreground"
                  />
                  {page.title}
                  <span className="ml-auto text-xs text-muted-foreground">
                    {page.group}
                  </span>
                </CommandItem>
              ))}
            </CommandGroup>
          )}
        </CommandList>
      </Command>
    </CommandDialog>
  );
}
