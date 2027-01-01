import { useEffect, useLayoutEffect, useRef, useState } from "preact/hooks";
import {
  Activity, ArrowLeft, ArrowUpRight, Bot, Check, CheckCheck, CircleCheck,
  CircleX, Hand, Inbox, PackageOpen, Search, ShieldCheck, TerminalSquare, X,
} from "lucide-preact";
import type { ArtifactEntry, TerminalInfo, UpdateActivityView } from "../../shared/types";
import { formatWorkingDuration } from "../lib/agent-status";
import { filterInbox, inboxGroups, openInboxItem, type InboxGroup, type InboxRow, type InboxView } from "../lib/inbox";
import { AccessPanel } from "./AccessPanel";
import { ArtifactPanel } from "./ArtifactPanel";
import { ProgramReports } from "./ProgramActivity";
import "./attention-inbox.css";

interface Props {
  rows: InboxRow[];
  terminals: TerminalInfo[];
  artifacts: ArtifactEntry[];
  onClose: () => void;
  onTerminal: (id: string) => void;
  onArtifact: (entry: ArtifactEntry) => void;
  onRead: (id: string, update: UpdateActivityView) => Promise<void>;
}

function symbol(row: InboxRow) {
  if (row.source === "access") return ShieldCheck;
  if (row.source === "panel") return PackageOpen;
  if (row.group === "failed") return CircleX;
  if (row.group === "waiting") return Hand;
  if (row.source === "agent") return Bot;
  if (row.group === "ready") return CircleCheck;
  return row.source === "program" ? Activity : TerminalSquare;
}

export default function AttentionInbox({ rows, terminals, artifacts, onClose, onTerminal, onArtifact, onRead }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const search = useRef<HTMLInputElement>(null);
  const back = useRef<HTMLButtonElement>(null);
  const [view, setView] = useState<InboxView>({ page: "queue" });
  const [filter, setFilter] = useState<"inbox" | "working">("inbox");
  const [query, setQuery] = useState("");
  const [cursor, setCursor] = useState<string>();
  const [notice, setNotice] = useState("");
  const [now, setNow] = useState(Date.now);
  const [saving, setSaving] = useState(false);

  const items = filterInbox(rows, filter, query);
  const running = rows.filter((row) => row.group === "working").length;
  const selected = Math.max(0, items.findIndex((item) => item.key === cursor));
  const terminal = view.page === "queue" ? undefined : terminals.find((t) => t.id === view.terminalId);
  const artifact = view.page === "panel" && artifacts.find(
    (entry) => entry.id === view.artifactId && entry.sessionId === view.terminalId,
  );

  useLayoutEffect(() => {
    const current = dialog.current!;
    current.showModal();
    return () => current.close();
  }, []);
  useLayoutEffect(() => {
    setNotice("");
    if (view.page !== "queue") back.current?.focus();
    else if (!matchMedia("(pointer: coarse)").matches) search.current?.focus();
  }, [view]);
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 10_000);
    return () => clearInterval(timer);
  }, []);
  useEffect(() => {
    if (!notice) return;
    const timer = window.setTimeout(() => setNotice(""), 5000);
    return () => clearTimeout(timer);
  }, [notice]);

  function open(row: InboxRow) {
    setCursor(row.key);
    const detail = openInboxItem(row);
    if (detail) setView(detail);
    else onTerminal(row.terminal.id);
  }
  function goBack() {
    setView({ page: "queue" });
  }
  function navigate(event: KeyboardEvent) {
    if (event.isComposing || event.altKey || event.metaKey || event.ctrlKey) return;
    if (event.key === "Enter" && items[selected]) {
      event.preventDefault();
      open(items[selected]);
    }
    if (!items.length || (event.key !== "ArrowDown" && event.key !== "ArrowUp")) return;
    event.preventDefault();
    const offset = event.key === "ArrowDown" ? 1 : -1;
    const index = (selected + offset + items.length) % items.length;
    setCursor(items[index]!.key);
    dialog.current?.querySelector(`[data-inbox-index="${index}"]`)?.scrollIntoView({ block: "nearest" });
  }

  async function markRead(batch: InboxRow[]) {
    const updates = new Map<string, UpdateActivityView>();
    for (const { terminal, read } of batch) {
      if (read) updates.set(terminal.id, { ...updates.get(terminal.id), ...read });
    }
    setSaving(true);
    try {
      const results = await Promise.allSettled(Array.from(updates, ([id, update]) => onRead(id, update)));
      if (results.some((result) => result.status === "rejected")) setNotice("Some results could not be marked read. Try again.");
    } finally {
      setSaving(false);
    }
  }

  return (
    <dialog
      class={`attention-inbox ${view.page}`}
      ref={dialog}
      aria-label="Attention inbox"
      onCancel={(event) => {
        event.preventDefault();
        if (view.page === "queue") onClose();
        else goBack();
      }}
      onClick={(event) => {
        if (event.target === dialog.current && view.page === "queue") onClose();
      }}
    >
      <div class="inbox-body">
        <header class="inbox-head">
          {view.page === "queue" ? (
            <>
              <button
                aria-pressed={filter === "inbox"}
                onClick={() => setFilter("inbox")}
              ><Inbox size={15} /> Inbox <span>{rows.length - running}</span></button>
              <button
                aria-pressed={filter === "working"}
                onClick={() => setFilter("working")}
              ><Activity size={15} /> Running <span>{running}</span></button>
            </>
          ) : (
            <>
              <button ref={back} onClick={goBack}><ArrowLeft size={15} /> Inbox</button>
              <strong title={terminal?.path}>{terminal?.name}</strong>
              {artifact && <button onClick={() => onArtifact(artifact)} title="Open panel in a tab"><ArrowUpRight size={14} /> Open tab</button>}
              {terminal && <button onClick={() => onTerminal(terminal.id)} aria-label="Go to terminal" title="Go to terminal"><TerminalSquare size={15} /></button>}
            </>
          )}
          <button class="inbox-close" onClick={onClose} aria-label="Close inbox"><X size={16} /></button>
        </header>
        {notice && <div class="inbox-notice" role="status">{notice}</div>}
        {view.page === "queue" ? (
          <>
            <label class="inbox-search">
              <Search size={15} />
              <input
                ref={search} value={query} aria-label="Filter inbox" placeholder="Filter by terminal, workspace or message"
                onInput={(event) => { setCursor(undefined); setQuery(event.currentTarget.value); }}
                onKeyDown={navigate}
              />
              {query && <button aria-label="Clear inbox filter" onClick={() => { setQuery(""); search.current?.focus(); }}><X size={14} /></button>}
            </label>
            <div class="inbox-list">
              {!items.length && (
                <div class="inbox-empty">
                  {query ? <Search size={25} /> : filter === "working" ? <Activity size={25} /> : <CheckCheck size={25} />}
                  <strong>{query ? "No matches" : filter === "working" ? "No running jobs" : "All caught up"}</strong>
                  {query ? "Try another search." : filter === "working"
                    ? "Long commands, agents and program progress appear here."
                    : "Questions, access requests, reviews and results appear here."}
                </div>
              )}
              {(Object.keys(inboxGroups) as InboxGroup[]).map((group) => {
                const batch = items.filter((row) => row.group === group);
                if (!batch.length) return null;
                const start = items.indexOf(batch[0]!);
                return (
                  <section key={group} class={`inbox-group ${group}`} aria-label={inboxGroups[group]}>
                    <header>
                      <h3>{inboxGroups[group]} · {batch.length}</h3>
                      {group === "ready" && batch.length > 1 && (
                        <button disabled={saving} onClick={() => void markRead(batch)}>
                          <CheckCheck size={13} /> Mark all as read
                        </button>
                      )}
                    </header>
                    {batch.map((row, i) => {
                      const Icon = symbol(row);
                      const index = start + i;
                      return (
                        <div class={`inbox-row ${index === selected ? "selected" : ""}`} key={row.key} data-inbox-index={index}>
                          <button
                            class="inbox-item"
                            onClick={() => open(row)}
                            onFocus={() => setCursor(row.key)}
                            onKeyDown={(event) => {
                              if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
                              search.current?.focus();
                              navigate(event);
                            }}
                            title={`${row.terminal.path}\n${row.detail}`}
                          >
                            <Icon class={`inbox-icon ${row.source}`} size={16} />
                            <span class="inbox-item-content">
                              <span class="inbox-primary">
                                <strong>{row.label}</strong>
                                <span>{row.terminal.path || row.terminal.name}</span>
                              </span>
                              <span class="inbox-detail">{row.detail}</span>
                              {row.progress != null && <progress max={100} value={row.progress} aria-label="Progress" />}
                            </span>
                            <span class="inbox-meta">
                              {row.progress != null && <strong>{row.progress}%</strong>}
                              {row.time != null && <time title={new Date(row.time).toLocaleString()}>{formatWorkingDuration(now - row.time).split(" ")[0]}</time>}
                            </span>
                          </button>
                          {row.read && (
                            <button
                              class="inbox-read" title="Mark read" aria-label={`Mark ${row.label} read`}
                              disabled={saving} onClick={() => void markRead([row])}
                            ><Check size={15} /></button>
                          )}
                        </div>
                      );
                    })}
                  </section>
                );
              })}
            </div>
            <footer class="inbox-hints">
              <span><kbd>↑</kbd> <kbd>↓</kbd> Move</span><span><kbd>Enter</kbd> Open</span><span><kbd>Esc</kbd> Close</span>
            </footer>
          </>
        ) : view.page === "reports" && terminal?.programs?.length ? (
          <div class="process-inspector-scroll">
            <ProgramReports programs={terminal.programs} />
          </div>
        ) : view.page === "access" && terminal ? (
          <AccessPanel key={terminal.id} open terminal={terminal} onClose={goBack} onNotice={setNotice} />
        ) : artifact && artifact.panel && terminal ? (
          <ArtifactPanel sessionId={terminal.id} id={artifact.id} summary={artifact.panel} onNotice={setNotice} />
        ) : (
          <div class="inbox-empty"><Inbox size={24} />This request is no longer available.</div>
        )}
      </div>
    </dialog>
  );
}
