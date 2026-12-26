import { Badge } from "~/components/ui/badge";
import type { Effect } from "~/lib/tools.server";
import { cn } from "~/lib/utils";

const styles: Record<Effect, string> = {
  "Read only": "text-foreground/60",
  Writes: "text-foreground/80",
  "Uses the network": "text-[#0369a1] dark:text-[#79b8ff]",
  "Sends requests": "text-[#6d28d9] dark:text-[#b392f0]",
  Destructive: "text-destructive",
};

export function EffectBadge({ effect }: { effect: Effect }) {
  return (
    <Badge
      variant="outline"
      className={cn(
        "h-5 rounded-none border-line-warm bg-transparent font-mono text-[10px] font-normal",
        styles[effect],
      )}
    >
      {effect}
    </Badge>
  );
}
