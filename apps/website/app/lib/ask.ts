export function askUrl(assistant: "claude" | "chatgpt", slug: string) {
  const page = `${window.location.origin}/docs/${slug}.md`;
  const prompt = `Read ${page} so I can ask you questions about it.`;
  const base =
    assistant === "claude"
      ? "https://claude.ai/new?q="
      : "https://chatgpt.com/?q=";
  return base + encodeURIComponent(prompt);
}
