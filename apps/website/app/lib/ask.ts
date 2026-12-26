export function askUrl(
  assistant: "claude" | "chatgpt",
  slug: string,
  question?: string,
) {
  const page = `${window.location.origin}/docs/${slug}.md`;
  const prompt = question
    ? `Read ${page} and use it to answer this question about API Testing MCP: ${question}`
    : `Read ${page} so I can ask you questions about it.`;
  const base =
    assistant === "claude"
      ? "https://claude.ai/new?q="
      : "https://chatgpt.com/?q=";
  return base + encodeURIComponent(prompt);
}
