import type { ArtifactEntry, ProgramStatus, TerminalInfo, UpdateActivityView } from "../../shared/types";
import { activityView } from "./activity-view";
import { agentNeedsAttention } from "./agent-attention";
import { commandNeedsAttention } from "./command-status";
import { programDescription, programTitle, reportedCommand, unreadProgram } from "./program-status";

export const inboxGroups = {
  waiting: "Needs you",
  failed: "Failed",
  ready: "Finished",
  working: "Running",
};

export type InboxGroup = keyof typeof inboxGroups;
type Source = "access" | "panel" | "agent" | "command" | "program";

export interface InboxRow {
  key: string;
  terminal: TerminalInfo;
  group: InboxGroup;
  source: Source;
  label: string;
  detail: string;
  time?: number;
  progress?: number | null;
  artifact?: ArtifactEntry;
  read?: UpdateActivityView;
  resultCount?: number;
}

export type InboxView =
  | { page: "queue" }
  | { page: "reports"; terminalId: string }
  | { page: "access"; terminalId: string }
  | { page: "panel"; terminalId: string; artifactId: string };

export function openInboxItem(row: InboxRow): InboxView | null {
  const terminalId = row.terminal.id;
  if (row.source === "access") return { page: "access", terminalId };
  if ((row.resultCount ?? 0) > 1) return { page: "reports", terminalId };
  if (row.artifact) return { page: "panel", terminalId, artifactId: row.artifact.id };
  return null;
}

function programRows(terminal: TerminalInfo, rows: InboxRow[]) {
  const results: ProgramStatus[] = [];
  for (const record of terminal.programs ?? []) {
    if (unreadProgram(terminal, record)) results.push(record);
    if (record.state !== "working" && record.state !== "blocked") continue;
    const reason = record.kind === "auth" ? "Sign in" : record.kind === "permission"
      ? "Permission requested" : record.kind === "question" ? "Question" : "Waiting for input";
    rows.push({
      key: `program:${terminal.id}:${record.id}`,
      group: record.state === "working" ? "working" : "waiting",
      source: "program", terminal, label: programTitle(record),
      detail: record.message || (record.state === "working" ? "Running" : reason),
      time: record.updatedAt, progress: record.progress,
    });
  }
  // Program results share one per-terminal read watermark. Show the whole
  // group together, so marking a success read can never hide a sibling error.
  if (!results.length) return;
  const failed = results.filter((r) => r.state === "error");
  const latest = Math.max(...results.map((r) => r.updatedAt));
  const first = failed.at(-1) ?? results.at(-1)!;
  rows.push({
    key: `results:${terminal.id}`, terminal, group: failed.length ? "failed" : "ready",
    source: "program", time: latest, read: { programCompletedAt: latest }, resultCount: results.length,
    label: results.length === 1 ? programTitle(first)
      : `${results.length} results${failed.length ? ` · ${failed.length} failed` : ""}`,
    detail: results.length === 1 ? first.message || (failed.length ? "Failed" : "Finished")
      : [...failed, ...results.filter((r) => r.state === "done")].map(programDescription).join(" · "),
  });
}

const groupOrder: Record<InboxGroup, number> = { waiting: 0, failed: 1, ready: 2, working: 3 };

export function inboxRows(terminals: TerminalInfo[], artifacts: ArtifactEntry[]): InboxRow[] {
  const rows: InboxRow[] = [];
  const byId = new Map(terminals.map((terminal) => [terminal.id, terminal]));
  for (const terminal of terminals) {
    const { id, agent, command } = terminal;
    const access = terminal.pendingAccessRequests ?? 0;
    const seen = activityView(terminal);
    if (access) {
      rows.push({
        key: `access:${id}`, terminal, source: "access", group: "waiting",
        label: access === 1 ? "Access request" : `${access} access requests`,
        detail: "Review in Access",
      });
    }
    const blocked = agent?.status === "blocked";
    if (agent && blocked && !access) {
      rows.push({
        key: `question:${id}`, terminal, source: "agent", group: "waiting",
        label: `${agent.kind} needs input`, detail: agent.activity?.label || "Answer in the terminal",
        time: agent.statusChangedAt,
      });
    } else if (agent && agentNeedsAttention(agent, seen.agentCompletedAt)) {
      rows.push({
        key: `agent:${id}`, terminal, source: "agent", group: "ready",
        label: `${agent.kind} finished`, detail: agent.summary || "Review the last turn",
        time: agent.completedAt!, read: { agentCompletedAt: agent.completedAt! },
      });
    } else if (agent?.status === "working" && !access) {
      rows.push({
        key: `agent:${id}`, terminal, source: "agent", group: "working",
        label: agent.kind, detail: agent.activity?.label || "Working", time: agent.statusChangedAt,
      });
    }
    programRows(terminal, rows);
    if (command && !reportedCommand(terminal)) {
      if (commandNeedsAttention(command, seen.commandCompletedAt)) {
        rows.push({
          key: `command:${id}`, terminal, source: "command", group: "ready",
          label: command.name, detail: "Command finished", time: command.completedAt!,
          read: { commandCompletedAt: command.completedAt! },
        });
      } else if (command.status === "running") {
        rows.push({
          key: `command:${id}`, terminal, source: "command", group: "working",
          label: command.name, detail: "Running", time: command.startedAt,
        });
      }
    }
  }
  for (const artifact of artifacts) {
    const terminal = byId.get(artifact.sessionId);
    if (!terminal || artifact.panel?.status !== "pending") continue;
    const count = artifact.panel.items;
    rows.push({
      key: `panel:${terminal.id}:${artifact.id}`, group: "waiting", source: "panel",
      terminal, artifact, time: artifact.modifiedAt, label: artifact.panel.title,
      detail: count ? `Review ${count} ${count === 1 ? "item" : "items"}` : "Response requested",
    });
  }
  return rows.sort((a, b) => groupOrder[a.group] - groupOrder[b.group]
    || Number(b.source === "access") - Number(a.source === "access")
    || (a.group === "waiting" ? (a.time ?? 0) - (b.time ?? 0) : (b.time ?? 0) - (a.time ?? 0))
    || a.key.localeCompare(b.key));
}

export function filterInbox(rows: InboxRow[], filter: "inbox" | "working", query: string): InboxRow[] {
  const words = query.toLowerCase().trim().split(/\s+/);
  return rows.filter((row) => {
    if ((row.group === "working") !== (filter === "working")) return false;
    if (!query) return true;
    const terms = [row.terminal.path, row.terminal.name, row.terminal.workspace,
      row.label, row.detail, row.source, inboxGroups[row.group]].join(" ").toLowerCase();
    return words.every((word) => terms.includes(word));
  });
}
