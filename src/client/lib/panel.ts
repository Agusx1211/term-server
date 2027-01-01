import type { ArtifactEntry, PanelDefinition, PanelDocument, PanelDraft, PanelSummary } from "../../shared/types";
import { api, ApiError } from "./api";

export type PanelState =
  | { phase: "loading" }
  | { phase: "failed"; error: string }
  | { phase: "live" | "refreshing" | "sent"; document: PanelDocument }
  | { phase: "editing" | "sending"; document: PanelDocument; draft: PanelDraft; error?: string };

export function remaining(panel: PanelDefinition, draft: PanelDraft) {
  const items = panel.items.filter((item) => !draft.reviews[item.id]?.choice).length;
  const fields = panel.fields.filter((field) => {
    const value = draft.answers[field.id];
    return field.required && !(typeof value === "string" ? value.trim() : value?.length);
  }).length;
  return { items, fields };
}

export function reviewItem(draft: PanelDraft, id: string, update: Partial<PanelDraft["reviews"][string]>): PanelDraft {
  const current = draft.reviews[id];
  return { ...draft, reviews: { ...draft.reviews, [id]: {
    choice: update.choice ?? current?.choice ?? "",
    note: update.note ?? current?.note ?? "",
  } } };
}

export function decideRemaining(panel: PanelDefinition, draft: PanelDraft, choice: string): PanelDraft {
  const reviews = { ...draft.reviews };
  for (const item of panel.items) {
    if (!reviews[item.id]?.choice) reviews[item.id] = { note: reviews[item.id]?.note ?? "", choice };
  }
  return { ...draft, reviews };
}

export function answerField(draft: PanelDraft, id: string, value: string | string[] | undefined): PanelDraft {
  const answers = { ...draft.answers };
  if (value === undefined) delete answers[id];
  else answers[id] = value;
  return { ...draft, answers };
}

function loaded(document: PanelDocument): PanelState {
  if (document.response) return { phase: "sent", document };
  if (!document.panel.actions.length) return { phase: "live", document };
  return { phase: "editing", document, draft: { reviews: {}, answers: {} } };
}

// The drawer and the full tab share a single draft and submission per revision.
// Nothing in this store can enter the PTY or invoke a system command.
export class PanelSession {
  private state: PanelState = { phase: "loading" };
  private gallery = { index: 0, filter: "all" };
  private subscribers = new Set<() => void>();
  private request?: AbortController;

  constructor(
    readonly sessionId: string,
    readonly id: string,
    readonly revision: string,
    readonly previousDraft?: PanelDraft,
    previousDashboard?: PanelDocument,
  ) {
    if (previousDashboard) this.state = { phase: "refreshing", document: previousDashboard };
  }

  unsent(): PanelDraft | undefined {
    if (!("draft" in this.state)) return undefined;
    const { draft } = this.state;
    return Object.keys(draft.reviews).length || Object.keys(draft.answers).length ? draft : undefined;
  }

  snapshot = () => this.state;
  gallerySnapshot = () => this.gallery;
  subscribe = (notify: () => void) => {
    this.subscribers.add(notify);
    return () => { this.subscribers.delete(notify); };
  };

  private transition(next: PanelState) {
    this.state = next;
    for (const notify of this.subscribers) notify();
  }

  navigate(index: number, filter: string) {
    if (!("document" in this.state) || !this.state.document.panel.items[index]) return;
    this.gallery = { index, filter };
    for (const notify of this.subscribers) notify();
  }

  update(draft: PanelDraft) {
    if (this.state.phase !== "editing") return;
    this.transition({ phase: "editing", document: this.state.document, draft });
  }

  sync(status: PanelSummary["status"]) {
    if (this.state.phase === "loading" || this.state.phase === "refreshing"
      || (status === "submitted" && this.state.phase === "editing")) {
      void this.reload();
    }
  }

  cancelLoad() {
    this.request?.abort();
  }

  async reload() {
    if (this.request || this.state.phase === "sending") return;
    const controller = new AbortController();
    this.request = controller;
    const editing = this.state.phase === "editing";
    if (!editing && this.state.phase !== "refreshing") this.transition({ phase: "loading" });
    try {
      const doc = await api.panel(this.sessionId, this.id, controller.signal);
      if (doc.revision !== this.revision) throw new Error("The panel changed. Waiting for the new version.");
      this.transition(loaded(doc));
    } catch (reason) {
      if (controller.signal.aborted) return;
      const error = reason instanceof Error ? reason.message : "Unable to open panel";
      this.transition(this.state.phase === "editing" ? { ...this.state, error } : { phase: "failed", error });
    } finally {
      this.request = undefined;
    }
  }

  async submit(action: string) {
    const current = this.state;
    if (this.request || current.phase !== "editing" || !current.document.panel.actions.includes(action)) return;
    const { items, fields } = remaining(current.document.panel, current.draft);
    if (items || fields) return;
    this.transition({ ...current, phase: "sending", error: undefined });
    try {
      const result = await api.submitPanel(this.sessionId, this.id, {
        revision: this.revision, action, ...current.draft,
      });
      this.transition(loaded(result));
    } catch (reason) {
      this.transition({ ...current, error: reason instanceof Error ? reason.message : "Unable to send response" });
      if (reason instanceof ApiError && reason.status === 409) await this.reload();
    }
  }
}

const sessions = new Map<string, PanelSession>();
const key = (session: string, id: string) => `${session}/${id}`;

export function panelSession(session: string, id: string, revision: string) {
  const name = key(session, id);
  let current = sessions.get(name);
  if (!current || current.revision !== revision) {
    // Keep old notes available for reference, but never silently apply a
    // decision to an item the producer may have replaced under the same id.
    const prior = current?.snapshot();
    const previous = current?.unsent() ?? (prior?.phase === "sent" ? undefined : current?.previousDraft);
    const dashboard = prior?.phase === "live" || prior?.phase === "refreshing" ? prior.document : undefined;
    current?.cancelLoad();
    current = new PanelSession(session, id, revision, previous, dashboard);
    sessions.set(name, current);
  }
  return current;
}

export function hasPanelDraft(sessionId?: string, id?: string): boolean {
  if (sessionId && id) return Boolean(sessions.get(key(sessionId, id))?.unsent());
  for (const session of sessions.values()) if (session.unsent()) return true;
  return false;
}

export function prunePanels(artifacts: ArtifactEntry[]) {
  if (!sessions.size) return;
  const keep = new Set(artifacts.map((entry) => key(entry.sessionId, entry.id)));
  for (const [name, session] of sessions) {
    if (keep.has(name)) continue;
    session.cancelLoad();
    sessions.delete(name);
  }
}
