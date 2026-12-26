import { useState } from "react";
import { ClaudeIcon, OpenAIIcon } from "~/components/brand-icons";
import { Button } from "~/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "~/components/ui/dialog";
import { Textarea } from "~/components/ui/textarea";
import { askUrl } from "~/lib/ask";
import { useShortcut } from "~/lib/shortcut";

export function AskAi({ slug }: { slug: string }) {
  const [open, setOpen] = useState(false);
  const [question, setQuestion] = useState("");
  useShortcut("i", () => setOpen((value) => !value));

  function ask(assistant: "claude" | "chatgpt") {
    window.open(
      askUrl(assistant, slug, question.trim()),
      "_blank",
      "noopener,noreferrer",
    );
    setOpen(false);
  }

  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger className="fixed right-4.75 bottom-5 z-30 hidden h-8.5 items-center border border-line-warm bg-accent text-sm text-[#78716c] transition-colors hover:text-foreground sm:flex dark:text-[#a5a09c]">
        <span className="pr-2.5 pl-[13.5px]">Ask AI</span>
        <span className="h-5 border-l border-foreground/15" />
        <kbd className="pr-3.5 pl-2.5 font-mono text-[10px] tracking-widest">
          ⌘I
        </kbd>
      </DialogTrigger>
      <DialogContent className="ring-line-warm">
        <DialogHeader>
          <DialogTitle>Ask about this page</DialogTitle>
          <DialogDescription>
            Opens a new chat in your own assistant, with your question and a
            link to this page.
          </DialogDescription>
        </DialogHeader>
        <Textarea
          autoFocus
          rows={4}
          value={question}
          onChange={(event) => setQuestion(event.target.value)}
          aria-label="Your question"
          placeholder="How do I test an endpoint that needs a login?"
        />
        <div className="grid grid-cols-2 gap-2">
          <Button disabled={!question.trim()} onClick={() => ask("claude")}>
            <ClaudeIcon /> Ask Claude
          </Button>
          <Button
            variant="outline"
            disabled={!question.trim()}
            onClick={() => ask("chatgpt")}
          >
            <OpenAIIcon /> Ask ChatGPT
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
