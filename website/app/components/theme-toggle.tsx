import { cn } from "~/lib/utils";

const KEY = "theme";

export const themeScript = `try{if(localStorage.getItem("${KEY}")==="light")document.documentElement.classList.remove("dark")}catch{}`;

export function ThemeToggle({ className }: { className?: string }) {
  function toggle() {
    const dark = document.documentElement.classList.toggle("dark");
    try {
      localStorage.setItem(KEY, dark ? "dark" : "light");
    } catch {}
  }

  return (
    <button
      type="button"
      onClick={toggle}
      aria-label="Switch between light and dark theme"
      className={cn("flex size-6 items-center justify-center", className)}
    >
      <svg
        viewBox="0 0 16 16"
        className="size-4 transition-transform duration-300 dark:rotate-180"
      >
        <path d="M8 1.5a6.5 6.5 0 0 0 0 13z" fill="currentColor" />
      </svg>
    </button>
  );
}
