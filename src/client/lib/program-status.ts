import type { ProgramStatus, TerminalInfo } from "../../shared/types";

export const programLabels = {
  idle: "Idle",
  working: "Working",
  blocked: "Needs you",
  done: "Done",
  error: "Failed",
} as const;

export function programTitle(record: ProgramStatus): string {
  return record.title || record.id || record.app || "Program";
}

export function programDescription(record: ProgramStatus): string {
  const title = programTitle(record);
  const detail = record.message || (record.kind === "auth" ? "Sign in"
    : record.kind === "question" ? "Question"
    : record.kind === "permission" ? "Permission requested" : programLabels[record.state]);
  return `${title} · ${detail}`;
}

export function programCompletion(terminal: TerminalInfo): number {
  return (terminal.programs ?? []).reduce((last, record) => (
    record.state === "done" || record.state === "error" ? Math.max(last, record.updatedAt) : last
  ), 0);
}

export function unreadProgram(terminal: TerminalInfo, record: ProgramStatus): boolean {
  return (record.state === "done" || record.state === "error")
    && record.updatedAt > (terminal.activityViewed?.programCompletedAt ?? 0);
}

// A report for a job replaces the generic "command finished" for the same job.
// A subsequent foreground command still gets its own normal timer and bell.
export function reportedCommand(terminal: TerminalInfo): boolean {
  const start = terminal.command?.startedAt;
  return start != null && Boolean(terminal.programs?.some((record) => (
    record.state === "working" || record.state === "blocked"
    || (record.state !== "idle" && record.updatedAt >= start
      && record.updatedAt <= (terminal.command?.completedAt ?? Infinity))
  )));
}

function priority(terminal: TerminalInfo, record: ProgramStatus): number {
  if (record.state === "blocked") return 4;
  if (record.state === "error" && unreadProgram(terminal, record)) return 3;
  if (record.state === "working") return 2;
  if (unreadProgram(terminal, record)) return 1;
  return 0;
}

export function primaryProgram(terminal: TerminalInfo): ProgramStatus | undefined {
  let top: ProgramStatus | undefined;
  let rank = 0;
  for (const record of terminal.programs ?? []) {
    const next = priority(terminal, record);
    if (next > rank || (next === rank && top && record.updatedAt > top.updatedAt)) {
      rank = next;
      top = record;
    }
  }
  return top;
}

// A fresh block or a result can trigger at most one alert per terminal per
// interval, even when many children finish at once or progress keeps changing.
export class ProgramAlerts {
  private previous = new Map<string, ProgramStatus[]>();
  private lastAlert = new Map<string, number>();
  private initialized = false;

  update(terminals: TerminalInfo[], now: number): Map<string, ProgramStatus> {
    const changes = new Map<string, ProgramStatus>();
    const next = new Map<string, ProgramStatus[]>();
    for (const terminal of terminals) {
      const current = terminal.programs ?? [];
      next.set(terminal.id, current);
      if (!this.initialized || !current.length) continue;
      const previous = this.previous.get(terminal.id) ?? [];
      const fresh = current.filter((entry) => {
        if (entry.state !== "blocked" && !unreadProgram(terminal, entry)) return false;
        const old = previous.find((item) => item.id === entry.id);
        return old?.state !== entry.state || (entry.state !== "blocked" && entry.updatedAt !== old.updatedAt);
      });
      const record = primaryProgram({ ...terminal, programs: fresh });
      if (!record) continue;
      const last = this.lastAlert.get(terminal.id);
      if (last != null && now - last < 5_000) continue;
      this.lastAlert.set(terminal.id, now);
      changes.set(terminal.id, record);
    }
    for (const id of this.lastAlert.keys()) if (!next.has(id)) this.lastAlert.delete(id);
    this.previous = next;
    this.initialized = true;
    return changes;
  }
}
