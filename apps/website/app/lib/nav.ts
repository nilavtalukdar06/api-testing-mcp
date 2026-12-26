import type { IconName } from "~/components/docs/icons";

export type DocPage = { slug: string; title: string; icon: IconName };
export type DocGroup = { title: string; icon: IconName; pages: DocPage[] };

export const docGroups: DocGroup[] = [
  {
    title: "Get Started",
    icon: "play",
    pages: [
      { slug: "introduction", title: "Introduction", icon: "book" },
      { slug: "features", title: "Features", icon: "check" },
      { slug: "how-it-works", title: "How It Works", icon: "flow" },
      { slug: "installation", title: "Installation", icon: "download" },
      { slug: "quick-start", title: "Quick Start", icon: "lightning" },
      { slug: "guide", title: "Guide", icon: "bookmark" },
    ],
  },
  {
    title: "Integrations",
    icon: "plugs",
    pages: [
      {
        slug: "integrations/claude-code",
        title: "Claude Code",
        icon: "claude-code",
      },
      { slug: "integrations/codex", title: "Codex", icon: "codex" },
      { slug: "integrations/cursor", title: "Cursor", icon: "cursor" },
      { slug: "integrations/vs-code", title: "VS Code", icon: "vs-code" },
      {
        slug: "integrations/gemini-cli",
        title: "Gemini CLI",
        icon: "gemini-cli",
      },
      { slug: "integrations/zed", title: "Zed", icon: "zed" },
      { slug: "integrations/opencode", title: "OpenCode", icon: "opencode" },
      { slug: "integrations/cline", title: "Cline", icon: "cline" },
      {
        slug: "integrations/other-clients",
        title: "Other Clients",
        icon: "mcp",
      },
    ],
  },
  {
    title: "Concepts",
    icon: "books",
    pages: [
      {
        slug: "concepts/environments",
        title: "APIs & Environments",
        icon: "stack",
      },
      { slug: "concepts/discovery", title: "Discovery", icon: "search" },
      { slug: "concepts/variables", title: "Variables", icon: "braces" },
      { slug: "concepts/authentication", title: "Authentication", icon: "key" },
    ],
  },
  {
    title: "Testing",
    icon: "flask",
    pages: [
      {
        slug: "testing/generating-tests",
        title: "Generating Tests",
        icon: "sparkle",
      },
      { slug: "testing/writing-tests", title: "Writing Tests", icon: "pencil" },
      { slug: "testing/assertions", title: "Assertions", icon: "check" },
      {
        slug: "testing/setup-and-cleanup",
        title: "Setup & Cleanup",
        icon: "broom",
      },
      { slug: "testing/running-tests", title: "Running Tests", icon: "play" },
    ],
  },
  {
    title: "Analysis",
    icon: "chart",
    pages: [
      { slug: "analysis/failures", title: "Failure Analysis", icon: "bug" },
      { slug: "analysis/regressions", title: "Regressions", icon: "trend" },
      { slug: "analysis/validation", title: "Validation", icon: "seal" },
      {
        slug: "analysis/reports-and-exports",
        title: "Reports & Exports",
        icon: "export",
      },
    ],
  },
  {
    title: "Tool Reference",
    icon: "wrench",
    pages: [
      { slug: "tools/apis", title: "APIs & Environments", icon: "stack" },
      { slug: "tools/discovery", title: "Discovery", icon: "search" },
      { slug: "tools/requests", title: "Requests", icon: "send" },
      { slug: "tools/writing-tests", title: "Writing Tests", icon: "pencil" },
      { slug: "tools/running-tests", title: "Running Tests", icon: "play" },
      { slug: "tools/validation", title: "Validation", icon: "seal" },
      { slug: "tools/analysis", title: "Analysis", icon: "chart" },
      { slug: "tools/export", title: "Export", icon: "export" },
    ],
  },
  {
    title: "Operations",
    icon: "gear",
    pages: [
      {
        slug: "operations/configuration",
        title: "Configuration",
        icon: "gear",
      },
      {
        slug: "operations/data-and-backups",
        title: "Data & Backups",
        icon: "database",
      },
      { slug: "operations/security", title: "Security", icon: "shield" },
      {
        slug: "operations/troubleshooting",
        title: "Troubleshooting",
        icon: "lifebuoy",
      },
      { slug: "operations/limits", title: "Limits", icon: "gauge" },
    ],
  },
  {
    title: "Project",
    icon: "git",
    pages: [
      { slug: "project/contributing", title: "Contributing", icon: "git" },
      { slug: "project/changelog", title: "Changelog", icon: "clock" },
    ],
  },
];

export const docPages = docGroups.flatMap((group) =>
  group.pages.map((page) => ({ ...page, group: group.title })),
);

export const isToolPage = (slug: string) => slug.startsWith("tools/");

export const integrations = docGroups[1].pages;
