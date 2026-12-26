import type { ReactNode } from "react";
import { Link } from "react-router";
import { GitHubIcon, McpIcon } from "~/components/brand-icons";
import { HeroMark } from "~/components/hero-mark";
import { Logo } from "~/components/logo";
import { ThemeToggle } from "~/components/theme-toggle";
import { MobileHeader, TopNav } from "~/components/top-nav";
import { site } from "~/lib/site";

const footerLinks = [
  { title: "Quick Start", to: "/docs/quick-start" },
  { title: "Changelog", to: "/docs/project/changelog" },
  { title: "Security", to: "/docs/operations/security" },
];

function PanelFooter() {
  return (
    <div className="absolute inset-x-4 bottom-5.25 flex items-center justify-between lg:right-3 lg:left-7">
      <nav
        aria-label="More"
        className="font-mono text-[11px] text-foreground/50"
      >
        {footerLinks.map((link, index) => (
          <span key={link.to}>
            {index > 0 && (
              <span className="mx-3 text-foreground/20 sm:mx-3.25">/</span>
            )}
            <Link
              to={link.to}
              className="transition-colors hover:text-foreground"
            >
              {link.title}
            </Link>
          </span>
        ))}
      </nav>
      <div className="flex items-center text-foreground/60">
        <a
          href={site.mcp}
          target="_blank"
          rel="noreferrer"
          aria-label="Model Context Protocol"
          className="p-1.5 transition-colors hover:text-foreground"
        >
          <McpIcon className="size-3.5" />
        </a>
        <a
          href={site.repo}
          target="_blank"
          rel="noreferrer"
          aria-label="GitHub"
          className="p-1.5 transition-colors hover:text-foreground"
        >
          <GitHubIcon className="size-3.5" />
        </a>
        <span className="mx-1.5 hidden h-3 border-l border-foreground/25 lg:block" />
        <ThemeToggle className="hidden text-foreground lg:flex" />
      </div>
    </div>
  );
}

export function SplitLayout({
  hero,
  children,
}: {
  hero: ReactNode;
  children: ReactNode;
}) {
  return (
    <div className="lg:flex">
      <MobileHeader />
      <aside className="relative flex h-135 items-center overflow-hidden border-b lg:sticky lg:top-0 lg:h-dvh lg:w-2/5 lg:shrink-0 lg:border-r lg:border-b-0 lg:border-line">
        <div
          aria-hidden
          className="absolute top-[22%] right-0 h-[60%] w-3/5 dashes"
        />
        <Logo className="absolute top-3.25 left-4 hidden lg:flex" />
        <HeroMark className="absolute top-[calc(50%-116px)] left-1/2 -translate-1/2" />
        <div className="relative w-full px-4 lg:px-7">{hero}</div>
        <PanelFooter />
      </aside>
      <div className="min-w-0 flex-1">
        <TopNav className="sticky top-0 z-30 border-line-warm" />
        <main>{children}</main>
      </div>
    </div>
  );
}

export function HeroButtons({
  primary,
  secondary,
}: {
  primary: { title: string; to: string };
  secondary: { title: string; to: string };
}) {
  return (
    <div className="flex h-9 text-sm font-medium">
      <Link
        to={primary.to}
        className="flex min-w-29 items-center justify-center bg-primary px-5 text-primary-foreground transition-opacity hover:opacity-85"
      >
        {primary.title}
      </Link>
      <Link
        to={secondary.to}
        className="relative ml-3 flex min-w-21.25 items-center justify-center hatch px-5 text-foreground/85 transition-colors hover:bg-foreground/5 hover:text-foreground"
      >
        <span
          aria-hidden
          className="absolute -inset-x-1.5 inset-y-0 border-y border-foreground/30"
        />
        <span
          aria-hidden
          className="absolute inset-x-0 -inset-y-1.5 border-x border-foreground/30"
        />
        <span
          aria-hidden
          className="absolute -right-2 -bottom-3.5 font-mono text-[10px] text-foreground/60"
        >
          +
        </span>
        {secondary.title}
      </Link>
    </div>
  );
}

export function SectionHeading({
  id,
  children,
  mono,
}: {
  id?: string;
  children: ReactNode;
  mono?: boolean;
}) {
  return (
    <div className="flex items-center gap-4">
      <h2
        id={id}
        className={
          mono
            ? "-mr-1 font-mono text-[15px]/[21.4px]"
            : "text-lg/7 font-medium tracking-tight text-foreground/80"
        }
      >
        {children}
      </h2>
      <span aria-hidden className="h-px flex-1 bg-foreground/10" />
    </div>
  );
}
