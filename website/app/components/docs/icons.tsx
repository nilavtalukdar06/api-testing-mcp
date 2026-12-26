import {
  BookBookmarkIcon,
  BookOpenTextIcon,
  BooksIcon,
  BracketsCurlyIcon,
  BroomIcon,
  BugIcon,
  ChartBarIcon,
  CheckSquareIcon,
  ClockCounterClockwiseIcon,
  DatabaseIcon,
  DownloadSimpleIcon,
  ExportIcon,
  FlaskIcon,
  FlowArrowIcon,
  GaugeIcon,
  GearSixIcon,
  GitBranchIcon,
  KeyIcon,
  LifebuoyIcon,
  LightningIcon,
  MagnifyingGlassIcon,
  PaperPlaneRightIcon,
  PencilSimpleIcon,
  PlayCircleIcon,
  PlugsIcon,
  SealCheckIcon,
  ShieldCheckIcon,
  SparkleIcon,
  StackIcon,
  TrendDownIcon,
  WrenchIcon,
} from "@phosphor-icons/react/dist/ssr";
import type { Icon } from "@phosphor-icons/react";
import type { ComponentType } from "react";
import {
  ClaudeCodeIcon,
  ClineIcon,
  CodexIcon,
  CursorIcon,
  GeminiCliIcon,
  McpIcon,
  OpenCodeIcon,
  VSCodeIcon,
  ZedIcon,
} from "~/components/brand-icons";

const filled = {
  play: PlayCircleIcon,
  book: BookOpenTextIcon,
  books: BooksIcon,
  bookmark: BookBookmarkIcon,
  flow: FlowArrowIcon,
  download: DownloadSimpleIcon,
  lightning: LightningIcon,
  plugs: PlugsIcon,
  stack: StackIcon,
  search: MagnifyingGlassIcon,
  braces: BracketsCurlyIcon,
  key: KeyIcon,
  flask: FlaskIcon,
  sparkle: SparkleIcon,
  pencil: PencilSimpleIcon,
  check: CheckSquareIcon,
  broom: BroomIcon,
  chart: ChartBarIcon,
  bug: BugIcon,
  trend: TrendDownIcon,
  seal: SealCheckIcon,
  export: ExportIcon,
  wrench: WrenchIcon,
  send: PaperPlaneRightIcon,
  gear: GearSixIcon,
  database: DatabaseIcon,
  shield: ShieldCheckIcon,
  lifebuoy: LifebuoyIcon,
  gauge: GaugeIcon,
  git: GitBranchIcon,
  clock: ClockCounterClockwiseIcon,
} satisfies Record<string, Icon>;

const brands = {
  "claude-code": ClaudeCodeIcon,
  codex: CodexIcon,
  cursor: CursorIcon,
  "vs-code": VSCodeIcon,
  "gemini-cli": GeminiCliIcon,
  zed: ZedIcon,
  opencode: OpenCodeIcon,
  cline: ClineIcon,
  mcp: McpIcon,
} satisfies Record<string, ComponentType<{ className?: string }>>;

export type IconName = keyof typeof filled | keyof typeof brands;

export function DocIcon({
  name,
  className,
}: {
  name: IconName;
  className?: string;
}) {
  if (name in brands) {
    const Brand = brands[name as keyof typeof brands];
    return <Brand className={className} />;
  }
  const Filled = filled[name as keyof typeof filled];
  return <Filled weight="fill" className={className} aria-hidden />;
}
