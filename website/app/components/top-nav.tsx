import { ArrowUpRight, ChevronDown, Menu } from "lucide-react";
import { useState, type ReactNode } from "react";
import { Link, useLocation } from "react-router";
import { DocIcon, type IconName } from "~/components/docs/icons";
import { Logo } from "~/components/logo";
import { ThemeToggle } from "~/components/theme-toggle";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "~/components/ui/dropdown-menu";
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
  SheetTrigger,
} from "~/components/ui/sheet";
import { integrations } from "~/lib/nav";
import { site } from "~/lib/site";
import { cn } from "~/lib/utils";

type MenuLink = { title: string; to: string; icon: IconName };

const integrationLinks: MenuLink[] = integrations.map((page) => ({
  title: page.title,
  to: `/docs/${page.slug}`,
  icon: page.icon,
}));

const resourceLinks: MenuLink[] = [
  { title: "Quick Start", to: "/docs/quick-start", icon: "lightning" },
  { title: "Security", to: "/docs/operations/security", icon: "shield" },
  {
    title: "Troubleshooting",
    to: "/docs/operations/troubleshooting",
    icon: "lifebuoy",
  },
  { title: "Contributing", to: "/docs/project/contributing", icon: "git" },
  { title: "Changelog", to: "/docs/project/changelog", icon: "clock" },
];

const label = "font-mono text-xs uppercase tracking-wider";
const cell = cn(
  label,
  "relative flex h-full flex-1 items-center justify-center gap-1.5 border-r border-line text-foreground/50 transition-colors hover:text-foreground",
);

function NavLink({
  to,
  active,
  children,
}: {
  to: string;
  active: boolean;
  children: ReactNode;
}) {
  return (
    <Link
      to={to}
      aria-current={active ? "page" : undefined}
      className={cn(
        cell,
        active &&
          "pb-0.5 text-foreground after:absolute after:inset-x-0 after:-bottom-px after:mb-px after:h-0.5 after:bg-foreground/60",
      )}
    >
      {children}
    </Link>
  );
}

function NavMenu({
  title,
  links,
  active,
}: {
  title: string;
  links: MenuLink[];
  active?: boolean;
}) {
  return (
    <DropdownMenu modal={false}>
      <DropdownMenuTrigger
        className={cn(
          cell,
          "group data-[state=open]:text-foreground",
          active && "text-foreground",
        )}
      >
        {title}
        <ChevronDown
          aria-hidden
          className="size-3 opacity-70 transition-transform group-data-[state=open]:rotate-180"
        />
      </DropdownMenuTrigger>
      <DropdownMenuContent
        sideOffset={0}
        className="p-0 shadow-none ring-line-warm"
      >
        {links.map((link) => (
          <DropdownMenuItem
            key={link.to}
            asChild
            className="h-9 cursor-pointer gap-2.5 px-4 text-muted-foreground"
          >
            <Link to={link.to}>
              <DocIcon name={link.icon} className="size-3.5 shrink-0" />
              {link.title}
            </Link>
          </DropdownMenuItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

export function TopNav({ className }: { className?: string }) {
  const { pathname } = useLocation();
  return (
    <nav
      aria-label="Main"
      className={cn("hidden h-11.25 border-b bg-background lg:flex", className)}
    >
      <NavLink to="/" active={pathname === "/"}>
        Readme
      </NavLink>
      <NavLink to="/docs/introduction" active={pathname.startsWith("/docs")}>
        Docs
      </NavLink>
      <NavMenu title="Integrations" links={integrationLinks} />
      <NavLink to="/tools" active={pathname.startsWith("/tools")}>
        Tools
      </NavLink>
      <NavMenu title="Resources" links={resourceLinks} />
      <a
        href={site.repo}
        target="_blank"
        rel="noreferrer"
        className={cn(
          label,
          "flex h-11 w-[109.5px] shrink-0 items-center justify-center gap-1.5 bg-primary text-primary-foreground transition-opacity hover:opacity-85",
        )}
      >
        GitHub
        <ArrowUpRight
          aria-hidden
          className="size-3.5 opacity-60"
          strokeWidth={1.5}
        />
      </a>
    </nav>
  );
}

export function MobileHeader({
  children,
}: {
  children?: (close: () => void) => ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const close = () => setOpen(false);
  const links = [
    { title: "Readme", to: "/" },
    { title: "Docs", to: "/docs/introduction" },
    { title: "Tools", to: "/tools" },
  ];
  return (
    <header className="sticky top-0 z-40 flex h-11.25 items-center border-b bg-background pl-4 lg:hidden">
      <Logo />
      <ThemeToggle className="mr-3 ml-auto" />
      <Sheet open={open} onOpenChange={setOpen}>
        <SheetTrigger
          aria-label="Open menu"
          className="flex h-full w-12 items-center justify-center border-l"
        >
          <Menu className="size-4" />
        </SheetTrigger>
        <SheetContent className="gap-0 overflow-y-auto">
          <SheetHeader className="sr-only">
            <SheetTitle>Menu</SheetTitle>
            <SheetDescription>Pages of this site</SheetDescription>
          </SheetHeader>
          <nav aria-label="Main" className="pt-11">
            {links.map((link) => (
              <Link
                key={link.to}
                to={link.to}
                onClick={close}
                className={cn(label, "flex h-11 items-center border-b px-4")}
              >
                {link.title}
              </Link>
            ))}
            <a
              href={site.repo}
              target="_blank"
              rel="noreferrer"
              className={cn(
                label,
                "flex h-11 items-center gap-1.5 border-b px-4",
              )}
            >
              GitHub <ArrowUpRight className="size-3.5" />
            </a>
          </nav>
          {children?.(close)}
        </SheetContent>
      </Sheet>
    </header>
  );
}
