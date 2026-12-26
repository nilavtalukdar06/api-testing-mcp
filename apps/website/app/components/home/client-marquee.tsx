import {
  ClaudeCodeIcon,
  ClineIcon,
  CodexIcon,
  CursorIcon,
  GeminiCliIcon,
  OpenCodeIcon,
  VSCodeIcon,
  ZedIcon,
} from "~/components/brand-icons";

const clients = [
  { name: "Claude Code", icon: ClaudeCodeIcon },
  { name: "Codex", icon: CodexIcon },
  { name: "Cursor", icon: CursorIcon },
  { name: "VS Code", icon: VSCodeIcon },
  { name: "Gemini CLI", icon: GeminiCliIcon },
  { name: "Zed", icon: ZedIcon },
  { name: "OpenCode", icon: OpenCodeIcon },
  { name: "Cline", icon: ClineIcon },
];

export function ClientMarquee() {
  return (
    <div>
      <div className="flex items-center gap-3">
        <span aria-hidden className="h-px flex-1 bg-line" />
        <h2 className="font-mono text-xs tracking-wider text-foreground/50 uppercase">
          Works with
        </h2>
      </div>
      <div className="mt-2 overflow-hidden mask-x-from-85% mask-x-to-100%">
        <div className="flex w-max animate-marquee hover:paused">
          {[0, 1].map((copy) => (
            <ul
              key={copy}
              aria-hidden={copy === 1}
              className="flex h-9 items-center"
            >
              {clients.map(({ name, icon: Icon }) => (
                <li
                  key={name}
                  className="flex items-center gap-2 px-5 text-[15px] font-medium tracking-tight whitespace-nowrap text-foreground/45 [&_svg]:grayscale"
                >
                  <Icon className="size-4.5 opacity-70" />
                  {name}
                </li>
              ))}
            </ul>
          ))}
        </div>
      </div>
    </div>
  );
}
