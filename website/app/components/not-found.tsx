import { Link } from "react-router";
import { SplitLayout } from "~/components/split-layout";
import { Button } from "~/components/ui/button";

export function NotFound() {
  return (
    <SplitLayout
      hero={
        <>
          <p className="font-mono text-xs text-foreground/50">404</p>
          <h1 className="mt-3 text-4xl/[45px] tracking-tight text-foreground/90">
            No endpoint matches this path
          </h1>
        </>
      }
    >
      <div className="px-4 py-16 lg:px-8">
        <p className="max-w-prose text-[15px]/6 text-foreground/80">
          The page may have moved, or the address may have a typo. The docs list
          every page.
        </p>
        <Button asChild className="mt-6 h-9 px-5">
          <Link to="/docs/introduction">Open the docs</Link>
        </Button>
      </div>
    </SplitLayout>
  );
}
