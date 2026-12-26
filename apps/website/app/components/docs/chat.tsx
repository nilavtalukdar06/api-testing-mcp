import { Chat as ChatState, useChat } from "@ai-sdk/react";
import { DefaultChatTransport, type UIMessage } from "ai";
import { BookIcon } from "lucide-react";
import type { ComponentProps } from "react";
import { Link } from "react-router";
import {
  Conversation,
  ConversationContent,
  ConversationEmptyState,
  ConversationScrollButton,
} from "~/components/ai-elements/conversation";
import {
  Message,
  MessageContent,
  MessageResponse,
} from "~/components/ai-elements/message";
import {
  PromptInput,
  PromptInputBody,
  PromptInputFooter,
  PromptInputSubmit,
  PromptInputTextarea,
} from "~/components/ai-elements/prompt-input";
import { Shimmer } from "~/components/ai-elements/shimmer";
import {
  Sources,
  SourcesContent,
  SourcesTrigger,
} from "~/components/ai-elements/sources";
import { Suggestion } from "~/components/ai-elements/suggestion";
import { Button } from "~/components/ui/button";
import { chatApi } from "~/lib/chat";

const suggestions = [
  "What can it do?",
  "How do I install the server?",
  "How do I test an endpoint that needs a login?",
  "How do I find regressions between two runs?",
];

const chat = new ChatState({
  transport: new DefaultChatTransport({ api: `${chatApi}/chat` }),
});

function DocLink({
  href = "",
  onNavigate,
  children,
}: ComponentProps<"a"> & { onNavigate: () => void }) {
  const className = "font-medium underline underline-offset-4";
  return href.startsWith("/") ? (
    <Link to={href} onClick={onNavigate} className={className}>
      {children}
    </Link>
  ) : (
    <a
      href={href}
      target="_blank"
      rel="noopener noreferrer"
      className={className}
    >
      {children}
    </a>
  );
}

function Answer({
  message,
  streaming,
  onNavigate,
}: {
  message: UIMessage;
  streaming: boolean;
  onNavigate: () => void;
}) {
  const text = message.parts
    .map((part) => (part.type === "text" ? part.text : ""))
    .filter(Boolean)
    .join("\n\n");
  const sources = message.parts.filter((part) => part.type === "source-url");
  if (!text) return streaming ? <Shimmer>Writing an answer…</Shimmer> : null;

  return (
    <>
      <MessageResponse
        isAnimating={streaming}
        components={{
          a: (props) => <DocLink {...props} onNavigate={onNavigate} />,
        }}
      >
        {text}
      </MessageResponse>
      {!streaming && sources.length > 0 && (
        <Sources className="mt-2 mb-0 text-muted-foreground">
          <SourcesTrigger count={sources.length} />
          <SourcesContent>
            {sources.map(({ sourceId, url, title }) => (
              <Link
                key={sourceId}
                to={url}
                onClick={onNavigate}
                className="flex items-center gap-2 hover:text-foreground"
              >
                <BookIcon className="size-4 shrink-0" /> {title}
              </Link>
            ))}
          </SourcesContent>
        </Sources>
      )}
    </>
  );
}

export default function Chat({ onNavigate }: { onNavigate: () => void }) {
  const { messages, sendMessage, regenerate, status, stop, error } = useChat({
    chat,
  });
  const busy = status === "submitted" || status === "streaming";

  function ask(question: string) {
    const text = question.trim();
    if (text && !busy) void sendMessage({ text });
  }

  return (
    <>
      <Conversation className="min-h-0">
        <ConversationContent className="min-h-full">
          {messages.length === 0 && (
            <ConversationEmptyState className="h-auto flex-1">
              <p className="text-muted-foreground">Try one of these</p>
              <div className="flex flex-col items-center gap-2">
                {suggestions.map((suggestion) => (
                  <Suggestion
                    key={suggestion}
                    suggestion={suggestion}
                    onClick={ask}
                    className="h-auto rounded-none py-2 whitespace-normal"
                  />
                ))}
              </div>
            </ConversationEmptyState>
          )}
          {messages.map((message) => (
            <Message key={message.id} from={message.role}>
              <MessageContent>
                {message.role === "user" ? (
                  <p className="whitespace-pre-wrap">
                    {message.parts.map((part) =>
                      part.type === "text" ? part.text : "",
                    )}
                  </p>
                ) : (
                  <Answer
                    message={message}
                    streaming={busy && message === messages.at(-1)}
                    onNavigate={onNavigate}
                  />
                )}
              </MessageContent>
            </Message>
          ))}
          {status === "submitted" && <Shimmer>Searching the docs…</Shimmer>}
          {error && (
            <div role="alert" className="flex items-center gap-3 text-sm">
              <p className="text-destructive">
                The question could not be answered.
              </p>
              <Button
                size="sm"
                variant="outline"
                onClick={() => void regenerate()}
              >
                Try again
              </Button>
            </div>
          )}
        </ConversationContent>
        <ConversationScrollButton />
      </Conversation>
      <PromptInput onSubmit={({ text }) => ask(text)} className="border-t p-4">
        <PromptInputBody>
          <PromptInputTextarea
            autoFocus
            onKeyDown={(event) => {
              if (busy && event.key === "Enter" && !event.shiftKey) {
                event.preventDefault();
              }
            }}
            maxLength={2000}
            aria-label="Your question"
            placeholder="Ask a question about the docs"
          />
        </PromptInputBody>
        <PromptInputFooter className="justify-end">
          <PromptInputSubmit
            status={error ? "ready" : status}
            onStop={() => void stop()}
          />
        </PromptInputFooter>
      </PromptInput>
    </>
  );
}
