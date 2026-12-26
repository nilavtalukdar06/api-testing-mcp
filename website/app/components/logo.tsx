import { Link } from "react-router";
import { cn } from "~/lib/utils";

export const markColumns = [3, 4, 5, 4, 3, 2, 1, 0];
export const markThickness = 3;

const path = markColumns
  .map((row, column) => `M${column} ${row}h1v${markThickness}h-1z`)
  .join("");

export function LogoMark({ className }: { className?: string }) {
  return (
    <svg
      viewBox="0 0 8 8"
      fill="currentColor"
      shapeRendering="crispEdges"
      aria-hidden="true"
      className={className}
    >
      <path d={path} />
    </svg>
  );
}

export function Logo({ className }: { className?: string }) {
  return (
    <Link
      to="/"
      aria-label="API Testing MCP home"
      className={cn("flex items-center gap-1.75", className)}
    >
      <LogoMark className="size-4.5" />
      <span className="text-[17px] leading-none font-normal tracking-[-0.02em]">
        API-TESTING.
      </span>
    </Link>
  );
}
