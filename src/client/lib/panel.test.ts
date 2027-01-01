import { afterEach, describe, expect, it, vi } from "vitest";
import type { PanelDocument, PanelDraft } from "../../shared/types";
import { api, ApiError } from "./api";
import {
  answerField, decideRemaining, hasPanelDraft, panelSession, PanelSession, prunePanels, remaining, reviewItem,
} from "./panel";

const doc: PanelDocument = {
  revision: "v1", response: null, responsePath: "/tmp/example/.response-v1.json",
  panel: {
    title: "Review images", version: 1, description: "", metrics: [],
    items: ["one", "two"].map((id) => ({ id, label: id, before: null, image: null, description: "" })),
    actions: ["Send"], choices: ["Keep", "Edit"],
    fields: [
      { id: "where", label: "Destination", type: "choice", options: ["public", "private"], required: true },
      { id: "note", label: "Notes", type: "text", options: [], required: true },
      { id: "sizes", label: "Sizes", type: "multiple", options: ["1x", "2x"], required: false },
    ],
  },
};
const empty: PanelDraft = { reviews: {}, answers: {} };
const complete = decideRemaining(doc.panel, { ...empty, answers: { where: "private", note: "Notes" } }, "Keep");
const sent: PanelDocument = {
  ...doc, response: { ...complete, action: "Send", submittedAt: 5, revision: "v1" },
};

afterEach(() => {
  vi.restoreAllMocks();
  prunePanels([]);
});

describe("interactive artifact panels", () => {
  it("counts required answers and lets an optional question be cleared", () => {
    const draft = { ...empty, answers: { where: "public", note: "   ", sizes: ["1x"] } };
    expect(remaining(doc.panel, draft)).toEqual({ items: 2, fields: 1 });
    const updated = answerField(draft, "sizes", undefined);
    expect(updated.answers).not.toHaveProperty("sizes");
    expect(draft.answers.sizes).toEqual(["1x"]);
  });

  it("bulk edits keep the previous decisions, notes and original undo target", () => {
    const a = reviewItem(empty, "one", { note: "Crop" });
    const b = reviewItem(a, "two", { note: "Contrast", choice: "Edit" });
    const applied = decideRemaining(doc.panel, b, "Keep");
    expect(applied.reviews).toEqual({
      one: { note: "Crop", choice: "Keep" }, two: { note: "Contrast", choice: "Edit" },
    });
    expect(remaining(doc.panel, b).items).toBe(1);
    expect(remaining(doc.panel, applied).items).toBe(0);
  });

  it("shares one draft across views, guards submission and locks the saved result", async () => {
    vi.spyOn(api, "panel").mockResolvedValue(doc);
    const submit = vi.spyOn(api, "submitPanel").mockResolvedValue(sent);
    const session = panelSession("session", "id", "v1");
    const phases: string[] = [];
    session.subscribe(() => phases.push(session.snapshot().phase));
    await session.reload();
    await session.submit("Send");
    expect(submit).not.toHaveBeenCalled();
    session.update(complete);
    expect(hasPanelDraft("session", "id")).toBe(true);
    expect(panelSession("session", "id", "v1")).toBe(session);
    await session.submit("Unknown");
    expect(submit).not.toHaveBeenCalled();
    await Promise.all([session.submit("Send"), session.submit("Send")]);
    expect(submit).toHaveBeenCalledTimes(1);
    expect(submit).toHaveBeenCalledWith("session", "id", { ...complete, action: "Send", revision: "v1" });
    session.update(empty);
    expect(phases).toEqual(["loading", "editing", "editing", "sending", "sent"]);
    expect(session.snapshot()).toEqual({ phase: "sent", document: sent });
    expect(hasPanelDraft()).toBe(false);
  });

  it("keeps a failed draft for retry and retrieves the winning device's response on conflict", async () => {
    vi.spyOn(api, "panel").mockResolvedValueOnce(doc).mockResolvedValueOnce(sent);
    vi.spyOn(api, "submitPanel").mockRejectedValueOnce(new Error("Disconnected"))
      .mockRejectedValueOnce(new ApiError("Already answered", 409));
    const session = new PanelSession("session", "art", "v1");
    await session.reload();
    session.update(complete);
    await session.submit("Send");
    expect(session.snapshot()).toMatchObject({ phase: "editing", error: "Disconnected", draft: complete });
    await session.submit("Send");
    expect(session.snapshot()).toEqual({ phase: "sent", document: sent });
  });

  it("retains old notes for reference without carrying consent across revisions or sessions", async () => {
    vi.spyOn(api, "panel").mockResolvedValueOnce(doc).mockResolvedValueOnce({ ...doc, revision: "v2" });
    const old = panelSession("s", "art", "v1");
    await old.reload();
    old.update(complete);
    const next = panelSession("s", "art", "v2");
    await next.reload();
    expect(next.previousDraft).toEqual(complete);
    expect(next.snapshot()).toMatchObject({ phase: "editing", draft: empty });
    expect(panelSession("other", "art", "v2").previousDraft).toBeUndefined();
    prunePanels([]);
    expect(panelSession("s", "art", "v2").previousDraft).toBeUndefined();
  });

  it("keeps live measurements on screen while the next sample loads", async () => {
    const first = { ...doc, panel: { ...doc.panel, actions: [], fields: [], items: [] } };
    vi.spyOn(api, "panel").mockResolvedValueOnce(first).mockResolvedValueOnce({ ...first, revision: "v2" });
    const current = panelSession("s", "art", "v1");
    await current.reload();
    const next = panelSession("s", "art", "v2");
    expect(next.snapshot()).toEqual({ phase: "refreshing", document: first });
    await next.reload();
    expect(next.snapshot()).toMatchObject({ phase: "live", document: { revision: "v2" } });
  });

  it("never edits a live dashboard and rejects a different definition during loading", async () => {
    vi.spyOn(api, "panel").mockResolvedValueOnce({ ...doc, panel: { ...doc.panel, actions: [], fields: [], items: [] } })
      .mockResolvedValueOnce({ ...doc, revision: "v2" });
    const session = new PanelSession("s", "art", "v1");
    await session.reload();
    session.update(complete);
    expect(session.snapshot().phase).toBe("live");
    await session.reload();
    expect(session.snapshot().phase).toBe("failed");
  });
});
