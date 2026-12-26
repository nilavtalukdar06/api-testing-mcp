import { lazy, Suspense, useState } from "react";
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
  SheetTrigger,
} from "~/components/ui/sheet";
import { Spinner } from "~/components/ui/spinner";
import { useShortcut } from "~/lib/shortcut";

const Chat = lazy(() => import("./chat"));

export function AskAi() {
  const [open, setOpen] = useState(false);
  useShortcut("i", () => setOpen((value) => !value));

  return (
    <Sheet open={open} onOpenChange={setOpen}>
      <SheetTrigger className="fixed right-4.75 bottom-5 z-30 flex h-8.5 items-center border border-line-warm bg-accent text-sm text-[#78716c] transition-colors hover:text-foreground dark:text-[#a5a09c]">
        <span className="px-[13.5px] sm:pr-2.5">Ask AI</span>
        <span className="hidden h-5 border-l border-foreground/15 sm:block" />
        <kbd className="hidden pr-3.5 pl-2.5 font-mono text-[10px] tracking-widest sm:block">
          ⌘I
        </kbd>
      </SheetTrigger>
      <SheetContent className="gap-0 data-[side=right]:w-full data-[side=right]:sm:max-w-lg">
        <SheetHeader className="border-b pr-12">
          <SheetTitle>Ask the docs</SheetTitle>
          <SheetDescription>
            Answers come from an OpenAI model and can be wrong. Do not share
            secrets.
          </SheetDescription>
        </SheetHeader>
        <Suspense fallback={<Spinner className="m-auto" />}>
          <Chat onNavigate={() => setOpen(false)} />
        </Suspense>
      </SheetContent>
    </Sheet>
  );
}
