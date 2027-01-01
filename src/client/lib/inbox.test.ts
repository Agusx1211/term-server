import { describe, expect, it } from "vitest";
import type { ArtifactEntry, ProgramStatus, TerminalInfo } from "../../shared/types";
import { currentActivityViewUpdate, mergeActivityViews } from "./activity-view";
import { documentTitle } from "./document-title";
import { filterInbox, inboxRows, openInboxItem } from "./inbox";
import { primaryProgram, ProgramAlerts, reportedCommand } from "./program-status";

function report(id: string, state: ProgramStatus["state"], updatedAt: number): ProgramStatus {
  return { id, state, updatedAt, title: null, progress: null, kind: null, app: null, message: null };
}

function terminal(id: string, programs: ProgramStatus[] = []): TerminalInfo {
  return {
    id, kind: "regular", name: id, path: `work/${id}`, workspace: "work", cwd: "/tmp", shell: "sh",
    program: "sh", color: "#abc", agent: null, command: null, createdAt: 0, pid: 1,
    status: "running", exitCode: null, clients: 1, programs,
  };
}

const artifact: ArtifactEntry = {
  id: "art", sessionId: "design", name: "test.panel.json", path: "/tmp/test.panel.json", kind: "file",
  size: 10, modifiedAt: 10, createdAt: 10, mime: "application/json", image: false, pdf: false,
  audio: false, video: false, editable: true,
  panel: { title: "Check icons", revision: "a", status: "pending", items: 2 },
};

describe("attention inbox", () => {
  it("keeps live actions ahead of results and prevents duplicate generic prompts", () => {
    const design = terminal("design");
    const approval = terminal("build");
    approval.pendingAccessRequests = 2;
    approval.agent = {
      status: "blocked", kind: "pi", startedAt: 5, statusChangedAt: 6, revision: 3,
      completedAt: null, summary: null,
    };
    const deployment = terminal("deploy", [
      { ...report("build", "working", 9), progress: 0 },
      { ...report("confirm", "blocked", 12), kind: "permission", message: "Restart staging?" },
    ]);
    const result = terminal("lint", [report("style", "error", 20)]);
    const done = terminal("backup");
    done.command = { name: "rsync", status: "completed", completedAt: 31, startedAt: 2, statusChangedAt: 31 };
    const rows = inboxRows([result, done, design, approval, deployment], [artifact]);
    expect(rows.map((r) => r.key)).toEqual([
      "access:build", "panel:design:art", "program:deploy:confirm", "results:lint", "command:backup", "program:deploy:build",
    ]);
    expect(openInboxItem(rows[0]!)).toEqual({ page: "access", terminalId: "build" });
    expect(openInboxItem(rows[1]!)).toEqual({ page: "panel", terminalId: "design", artifactId: "art" });
    expect(openInboxItem(rows[2]!)).toBeNull();
    expect(filterInbox(rows, "inbox", "STAGING work/deploy")).toEqual([rows[2]]);
    expect(filterInbox(rows, "working", "")).toMatchObject([{ progress: 0 }]);
    expect(rows.filter((item) => item.read)).toHaveLength(2);
    approval.pendingAccessRequests = 0;
    expect(inboxRows([approval], [artifact])).toMatchObject([{ key: "question:build" }]);
  });

  it("only queues panels that are waiting for an answer from a known session", () => {
    const design = terminal("design");
    expect(inboxRows([design], [artifact])).toHaveLength(1);
    expect(inboxRows([design], [
      { ...artifact, panel: { ...artifact.panel!, status: "submitted" } },
      { ...artifact, panel: { ...artifact.panel!, status: "live" } },
      { ...artifact, panel: undefined },
      { ...artifact, sessionId: "missing" },
    ])).toEqual([]);
  });

  it("groups sibling outcomes so a bulk read cannot hide failures", () => {
    const job = terminal("build", [
      report("lint", "error", 100), report("test", "done", 101), report("retry", "working", 102),
    ]);
    expect(primaryProgram(job)?.id).toBe("lint");
    expect(openInboxItem(inboxRows([job], [])[0]!)).toEqual({ page: "reports", terminalId: "build" });
    expect(inboxRows([job], [])).toMatchObject([
      { group: "failed", label: "2 results · 1 failed", read: { programCompletedAt: 101 } },
      { group: "working" },
    ]);
    expect(currentActivityViewUpdate(job)).toEqual({ programCompletedAt: 101 });
    job.activityViewed = { agentCompletedAt: 0, commandCompletedAt: 0, programCompletedAt: 101 };
    expect(primaryProgram(job)?.id).toBe("retry");
    expect(inboxRows([job], [])).toMatchObject([{ group: "working" }]);
    expect(currentActivityViewUpdate(job)).toBeNull();
    expect(mergeActivityViews(job.activityViewed, { ...job.activityViewed, programCompletedAt: 99 })).toEqual(job.activityViewed);
    job.programs = [report("test", "done", 104)];
    expect(currentActivityViewUpdate(job)).toEqual({ programCompletedAt: 104 });
  });

  it("does not count the inferred timer for an explicitly reported job twice", () => {
    const job = terminal("batch", [report("export", "working", 20)]);
    job.command = { name: "sh", status: "running", completedAt: null, startedAt: 21, statusChangedAt: 30 };
    expect(reportedCommand(job)).toBe(true);
    expect(inboxRows([job], [])).toHaveLength(1);
    expect(documentTitle([job])).toEqual("(1) term-server");
    job.programs = [report("login", "blocked", 30)];
    expect(documentTitle([job])).toEqual("(0) term-server");
    job.programs = [report("export", "done", 11)];
    expect(reportedCommand(job)).toBe(false);
    expect(inboxRows([job], [])).toHaveLength(2);
  });

  it("deduplicates initial state, polls, progress changes and simultaneous reports", () => {
    const alerts = new ProgramAlerts();
    const update = (time: number, ...records: ProgramStatus[]) =>
      alerts.update([terminal("batch", records)], time).get("batch");
    const first = report("test", "done", 1);
    const busy = report("build", "working", 2);
    const question = report("login", "blocked", 3);
    const error = report("fetch", "error", 4);
    expect(update(0, first)).toBeUndefined();
    expect(update(10, first, busy)).toBeUndefined();
    expect(update(20, first, busy, question, error)).toEqual(question);
    expect(update(30, question, report("child", "done", 6))).toBeUndefined();
    expect(update(6300, { ...question, progress: 55, updatedAt: 8 })).toBeUndefined();
    expect(update(8000, question, busy, report("child", "done", 10))?.id).toBe("child");
    expect(update(18000, question, busy, report("child", "done", 10))).toBeUndefined();
  });
});
