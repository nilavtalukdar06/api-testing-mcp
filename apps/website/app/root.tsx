import type { ReactNode } from "react";
import {
  isRouteErrorResponse,
  Links,
  Meta,
  Outlet,
  Scripts,
  ScrollRestoration,
} from "react-router";
import { NotFound } from "~/components/not-found";
import { themeScript } from "~/components/theme-toggle";
import type { Route } from "./+types/root";
import "./app.css";

const font = (file: string) => ({
  rel: "preload",
  href: `/fonts/${file}`,
  as: "font",
  type: "font/woff2",
  crossOrigin: "anonymous" as const,
});

export const links: Route.LinksFunction = () => [
  { rel: "icon", href: "/favicon.svg", type: "image/svg+xml" },
  font("Geist-Variable.woff2"),
  font("GeistMono-Variable.woff2"),
];

export function Layout({ children }: { children: ReactNode }) {
  return (
    <html lang="en" className="dark" suppressHydrationWarning>
      <head>
        <meta charSet="utf-8" />
        <meta name="viewport" content="width=device-width, initial-scale=1" />
        <script dangerouslySetInnerHTML={{ __html: themeScript }} />
        <Meta />
        <Links />
      </head>
      <body>
        {children}
        <ScrollRestoration />
        <Scripts />
      </body>
    </html>
  );
}

export default function App() {
  return <Outlet />;
}

export function ErrorBoundary({ error }: Route.ErrorBoundaryProps) {
  if (isRouteErrorResponse(error) && error.status === 404) return <NotFound />;
  const detail =
    import.meta.env.DEV && error instanceof Error ? error.stack : undefined;
  return (
    <main className="p-8">
      <h1 className="text-2xl font-semibold">This page could not be shown</h1>
      <p className="mt-2 text-muted-foreground">Reload it to try again.</p>
      {detail && (
        <pre className="mt-6 overflow-x-auto font-mono text-xs">{detail}</pre>
      )}
    </main>
  );
}
