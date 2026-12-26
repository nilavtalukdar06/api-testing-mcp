import { useEffect, useState } from "react";
import { cn } from "~/lib/utils";

export type TocItem = { id: string; text: string; depth: number };

const ROW = 32;
const STEP = 12;
const x = (depth: number) => (depth - 2) * STEP + 0.5;

function railPath(items: TocItem[]) {
  return items
    .map(({ depth }, index) => {
      const top = index * ROW + 6;
      return `${index ? "L" : "M"}${x(depth)} ${top}V${top + ROW - STEP}`;
    })
    .join("");
}

function useActiveHeading(items: TocItem[]) {
  const [active, setActive] = useState<string | undefined>(items[0]?.id);
  useEffect(() => {
    function update() {
      const { scrollY, innerHeight } = window;
      const atEnd =
        scrollY > 0 &&
        scrollY + innerHeight >= document.documentElement.scrollHeight - 2;
      const passed = items.filter(({ id }) => {
        const heading = document.getElementById(id);
        return heading && heading.getBoundingClientRect().top < 120;
      });
      setActive((atEnd ? items.at(-1) : (passed.at(-1) ?? items[0]))?.id);
    }
    update();
    window.addEventListener("scroll", update, { passive: true });
    window.addEventListener("resize", update);
    return () => {
      window.removeEventListener("scroll", update);
      window.removeEventListener("resize", update);
    };
  }, [items]);
  return active;
}

export function Toc({ items }: { items: TocItem[] }) {
  const active = useActiveHeading(items);
  const index = items.findIndex((item) => item.id === active);
  if (items.length === 0) return null;
  return (
    <nav aria-label="On this page" className="text-sm">
      <p className="flex h-5 items-center gap-2 text-muted-foreground">
        <svg
          viewBox="0 0 14 12"
          className="-ml-0.5 h-3 w-3.5"
          stroke="currentColor"
          strokeWidth="1.3"
          aria-hidden
        >
          <path d="M0 1h13.5M0 6h8.5M0 11h11" />
        </svg>
        On this page
      </p>
      <div className="relative mt-1.5 ml-2">
        <svg
          aria-hidden
          className="absolute top-0 left-0 overflow-visible"
          width={STEP * 2 + 1}
          height={items.length * ROW}
          fill="none"
        >
          <path d={railPath(items)} className="stroke-foreground/12" />
          {index >= 0 && (
            <path
              d={`M${x(items[index].depth)} ${index * ROW + 6}v${ROW - STEP}`}
              className="stroke-foreground"
            />
          )}
        </svg>
        <ul>
          {items.map((item) => (
            <li key={item.id}>
              <a
                href={`#${item.id}`}
                style={{ paddingLeft: x(item.depth) + STEP - 0.5 }}
                className={cn(
                  "block h-8 truncate leading-8 transition-colors hover:text-foreground",
                  item.id === active
                    ? "text-foreground"
                    : "text-muted-foreground",
                )}
              >
                {item.text}
              </a>
            </li>
          ))}
        </ul>
      </div>
    </nav>
  );
}
