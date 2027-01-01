import type { TerminalInfo } from "../../shared/types";
import { reportedCommand } from "./program-status";

export function documentTitle(terminals: TerminalInfo[]): string {
  const runningTasks = terminals.filter((terminal) => (
    terminal.agent?.status === "working" || terminal.programs?.some((record) => record.state === "working")
    || (terminal.command?.status === "running" && !reportedCommand(terminal))
  )).length;
  return `(${runningTasks}) term-server`;
}
