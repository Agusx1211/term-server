import { useEffect, useRef, useState } from "preact/hooks";
import { useSyncExternalStore } from "preact/compat";
import {
  Check, ChevronLeft, ChevronRight, CircleCheck, Copy, ImageOff,
  LoaderCircle, MessageSquare, RefreshCw, Send, Undo2,
} from "lucide-preact";
import type {
  PanelDefinition, PanelDraft, PanelField, PanelItem, PanelMetric, PanelSummary,
} from "../../shared/types";
import { api } from "../lib/api";
import { answerField, decideRemaining, panelSession, remaining, reviewItem, type PanelSession } from "../lib/panel";
import "./artifact-panel.css";

interface Props {
  sessionId: string;
  id: string;
  summary: PanelSummary;
  onNotice: (message: string) => void;
  onPaste?: (path: string) => void;
}

export function ArtifactPanel({ sessionId, id, summary, onNotice, onPaste }: Props) {
  const session = panelSession(sessionId, id, summary.revision);
  const state = useSyncExternalStore(session.subscribe, session.snapshot);
  useEffect(() => session.sync(summary.status), [session, summary.status]);

  if (state.phase === "loading") return <div class="artifact-inline-state"><LoaderCircle class="spin" size={16} /> Opening panel…</div>;
  if (state.phase === "failed") return (
    <div class="artifact-inline-state error">
      {state.error}
      <button class="artifact-inline-action" onClick={() => void session.reload()}><RefreshCw size={13} /> Retry</button>
    </div>
  );

  const { panel, response, revision, responsePath } = state.document;
  const draft = "draft" in state ? state.draft : response;
  const pending = draft && remaining(panel, draft);
  const missing = pending && (pending.items || pending.fields);
  const locked = state.phase !== "editing";
  const live = state.phase === "live" || state.phase === "refreshing";
  const update = (next: PanelDraft) => session.update(next);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(responsePath);
      onNotice("Copied response path");
    } catch { onNotice("Clipboard access was denied"); }
  };

  return (
    <section class="interactive-panel" aria-label={panel.title} data-phase={state.phase}>
      <div class="panel-scroll">
        <div class="panel-content">
          <div class="panel-intro">
            <h2>{panel.title}</h2>
            <span class="panel-status">{state.phase === "sent" ? "Sent" : live ? "Live" : "Review"}</span>
          </div>
          {panel.description && <p class="panel-description">{panel.description}</p>}
          {session.previousDraft && !response && (
            <details class="panel-previous">
              <summary>This panel changed. View your unsent answers from the previous version.</summary>
              <pre>{JSON.stringify(session.previousDraft, null, 2)}</pre>
            </details>
          )}
          {panel.metrics.length > 0 && (
            <div class="panel-metrics">
              {panel.metrics.map((metric, i) => <Metric key={i} metric={metric} />)}
            </div>
          )}
          {draft && panel.items.length > 0 && (
            <ReviewGallery
              key={revision}
              session={session}
              panel={panel}
              draft={draft}
              revision={revision}
              locked={locked}
              onUpdate={update}
            />
          )}
          {draft && panel.fields.map((field) => (
            <Field
              key={field.id}
              field={field}
              answer={draft.answers[field.id]}
              disabled={locked}
              onChange={(value) => update(answerField(draft, field.id, value))}
            />
          ))}
        </div>
      </div>
      {response ? (
        <footer class="panel-actions panel-sent">
          <span role="status"><CircleCheck size={15} /> Saved · {response.action}</span>
          <button onClick={() => void copy()} title={responsePath}><Copy size={13} /> Copy path</button>
          {onPaste && <button onClick={() => onPaste(responsePath)} title="Paste the response path into the originating terminal">Paste path</button>}
        </footer>
      ) : !live && (
        <footer class="panel-actions">
          {"error" in state && state.error && <div role="alert">{state.error}</div>}
          {pending && (
            <span aria-live="polite">
              {pending.items ? `${pending.items} left to review`
                : pending.fields ? `${pending.fields} required`
                : state.phase === "sending" ? "Sending…" : "Ready to send"}
            </span>
          )}
          {panel.actions.map((action, i) => (
            <button key={action} class={i === 0 ? "panel-primary" : ""} disabled={locked || Boolean(missing)}
              onClick={() => void session.submit(action)}>
              {i === 0 && <Send size={13} />} {action}
            </button>
          ))}
        </footer>
      )}
    </section>
  );
}

function Metric({ metric }: { metric: PanelMetric }) {
  const { series } = metric;
  const [sample, setSample] = useState<number>();
  const low = Math.min(...series);
  const high = Math.max(...series);
  const width = Math.max(1, series.length - 1);
  const x = (n: number) => 2 + n / width * 156;
  const y = (v: number) => high === low ? 17 : 30 - ((v - low) / (high - low)) * 26;

  return (
    <section class="panel-metric">
      <span>{metric.label}</span>
      <strong>{metric.value}</strong>
      {series.length > 1 && (
        <svg viewBox="0 0 160 34" preserveAspectRatio="none" role="img"
          aria-label={`${metric.label} history, ${series.join(", ")}`}
          onPointerMove={(event) => {
            const rect = event.currentTarget.getBoundingClientRect();
            setSample(Math.max(0, Math.min(width, Math.round(width * (event.clientX - rect.left) / rect.width))));
          }}
          onPointerLeave={() => setSample(undefined)}>
          <polyline points={series.map((value, i) => `${x(i)},${y(value)}`).join(" ")}
            vector-effect="non-scaling-stroke" fill="none" stroke="currentColor" stroke-width="1.5" />
          {sample != null && series[sample] != null && <circle cx={x(sample)} cy={y(series[sample])} r="2.5" fill="currentColor" />}
        </svg>
      )}
      {(metric.detail || series.length > 1) && <small>{sample != null && series[sample] != null
        ? `#${sample + 1} · ${series[sample]}` : metric.detail || `${series.length} samples`}</small>}
    </section>
  );
}

function Field({ field, answer, disabled, onChange }: {
  field: PanelField;
  answer: string | string[] | undefined;
  disabled: boolean;
  onChange: (value: string | string[] | undefined) => void;
}) {
  const selected = Array.isArray(answer) ? answer : [];
  return (
    <fieldset class="panel-field" disabled={disabled}>
      <legend>{field.label} {field.required && <span title="Required">*</span>}</legend>
      {field.type === "text" ? (
        <textarea value={typeof answer === "string" ? answer : ""} rows={3}
          maxLength={4096} aria-label={field.label} required={field.required}
          onInput={(event) => onChange(event.currentTarget.value)} />
      ) : (
        <div class="panel-options">
          {field.options.map((option) => {
            const checked = field.type === "choice" ? answer === option : selected.includes(option);
            return (
              <button key={option} type="button" aria-pressed={checked} onClick={() => {
                if (field.type === "choice") onChange(checked && !field.required ? undefined : option);
                else onChange(checked ? selected.filter((item) => item !== option) : [...selected, option]);
              }}>
                {checked && <Check size={13} />} {option}
              </button>
            );
          })}
        </div>
      )}
    </fieldset>
  );
}

const preview = (path: string, revision: string) => `${api.previewFileUrl({ path })}&version=${revision}`;

function Comparison({ item, revision }: { item: PanelItem; revision: string }) {
  const [split, setSplit] = useState(50);
  const [phase, setPhase] = useState<"loading" | "ready" | "failed">("loading");
  const container = useRef<HTMLDivElement>(null);
  if (!item.image) return null;
  const loaded = () => {
    const images = container.current?.querySelectorAll("img");
    if (images?.length && Array.from(images).every((image) => image.complete && image.naturalWidth)) {
      setPhase("ready");
    }
  };
  return (
    <div class="panel-compare" ref={container} aria-busy={phase === "loading"}>
      {phase === "failed" ? (
        <span class="panel-image-error"><ImageOff size={20} /> Preview unavailable</span>
      ) : (
        <>
          <img alt={item.label} src={preview(item.image, revision)} onLoad={loaded} onError={() => setPhase("failed")} />
          {item.before && (
            <>
              <div class="panel-before" style={{ clipPath: `inset(0 ${100 - split}% 0 0)` }}>
                <img alt={`Before · ${item.label}`} src={preview(item.before, revision)} onLoad={loaded} onError={() => setPhase("failed")} />
              </div>
              <span class="panel-compare-label">Before</span>
              <span class="panel-compare-label after">After</span>
              <div class="panel-seam" style={{ left: `${split}%` }}><ChevronLeft size={12} /><ChevronRight size={12} /></div>
              <input type="range" min="0" max="100" value={split} aria-label="Compare before and after"
                disabled={phase !== "ready"}
                onInput={(event) => setSplit(event.currentTarget.valueAsNumber)} />
            </>
          )}
          {phase === "loading" && <span class="panel-image-error"><LoaderCircle class="spin" size={18} /> Loading preview…</span>}
        </>
      )}
    </div>
  );
}

function ReviewGallery({ session, panel, draft, revision, locked, onUpdate }: {
  session: PanelSession;
  panel: PanelDefinition;
  draft: PanelDraft;
  revision: string;
  locked: boolean;
  onUpdate: (draft: PanelDraft) => void;
}) {
  const { index: selected, filter } = useSyncExternalStore(session.subscribe, session.gallerySnapshot);
  const [noteOpen, setNoteOpen] = useState(false);
  const [undo, setUndo] = useState<{ before: PanelDraft["reviews"]; after: PanelDraft["reviews"] }>();
  const currentThumb = useRef<HTMLButtonElement>(null);
  const { items, choices } = panel;
  const item = items[selected]!;
  const review = draft.reviews[item.id];
  const waiting = items.filter((entry) => !draft.reviews[entry.id]?.choice).length;
  const visible = items.map((entry, index) => ({ entry, index })).filter(({ entry }) => {
    const choice = draft.reviews[entry.id]?.choice;
    return filter === "all" || (filter === "open" ? !choice : choice === choices[Number(filter)]);
  });

  useEffect(() => {
    const button = currentThumb.current;
    const strip = button?.parentElement;
    if (!button || !strip) return;
    if (button.offsetLeft < strip.scrollLeft || button.offsetLeft + button.offsetWidth > strip.scrollLeft + strip.clientWidth) {
      strip.scrollLeft = button.offsetLeft - (strip.clientWidth - button.offsetWidth) / 2;
    }
  }, [selected, filter]);

  const select = (index: number, nextFilter = filter) => {
    session.navigate(index, nextFilter);
    setNoteOpen(false);
  };
  const move = (offset: number) => {
    if (!visible.length) return;
    const current = visible.findIndex((entry) => entry.index === selected);
    const next = current === -1 ? 0 : (current + offset + visible.length) % visible.length;
    select(visible[next]!.index);
  };
  const decide = (choice: string, advance: boolean) => {
    if (locked) return;
    const next = reviewItem(draft, item.id, { choice });
    onUpdate(next);
    setUndo(undefined);
    if (advance || filter !== "all") {
      const remaining = visible.filter(({ entry }) => !next.reviews[entry.id]?.choice);
      const target = remaining.find((entry) => entry.index > selected) ?? remaining[0];
      if (target) select(target.index);
      else if (filter !== "all") select(selected, "all");
    }
  };

  return (
    <section class="panel-review" aria-label="Review items" tabIndex={0} onKeyDown={(event) => {
      if (event.altKey || event.metaKey || event.ctrlKey || event.shiftKey
        || event.target instanceof HTMLTextAreaElement || event.target instanceof HTMLInputElement
        || event.target instanceof HTMLSelectElement) return;
      if (event.key === "ArrowRight" || event.key === "ArrowLeft") {
        move(event.key === "ArrowRight" ? 1 : -1);
      } else if (!locked && /^[1-8]$/.test(event.key) && choices[Number(event.key) - 1]) {
        decide(choices[Number(event.key) - 1]!, true);
      } else return;
      event.stopPropagation();
      event.preventDefault();
    }}>
      <div class="review-nav">
        <strong>{items.length - waiting} / {items.length} reviewed</strong>
        <div class="review-meter"><span style={{ width: `${(1 - waiting / items.length) * 100}%` }} /></div>
        <button aria-label="Previous item" disabled={visible.length < 2} onClick={() => move(-1)}><ChevronLeft size={16} /></button>
        <button aria-label="Next item" disabled={visible.length < 2} onClick={() => move(1)}><ChevronRight size={16} /></button>
      </div>
      <div class={`review-detail${item.image ? " has-image" : ""}`}>
        <Comparison key={item.id} item={item} revision={revision} />
        <div class="review-decision">
          <div class="review-item-title">
            <h3>{item.label}</h3>
            <span>{selected + 1} of {items.length}</span>
          </div>
          {item.description && <p class="panel-description">{item.description}</p>}
          <div class="panel-options">
            {choices.map((choice, i) => (
              <button key={choice} disabled={locked} aria-pressed={review?.choice === choice}
                title={`Press ${i + 1} to choose and advance`} onClick={() => decide(choice, false)}>
                {review?.choice === choice ? <Check size={13} /> : <kbd>{i + 1}</kbd>} {choice}
              </button>
            ))}
          </div>
          {noteOpen || review?.note ? (
            <textarea rows={2} placeholder="Feedback for this item" aria-label={`Note for ${item.label}`}
              value={review?.note ?? ""} maxLength={1024} disabled={locked}
              onInput={(event) => {
                setUndo(undefined);
                setNoteOpen(true);
                onUpdate(reviewItem(draft, item.id, { note: event.currentTarget.value }));
              }} />
          ) : !locked && (
            <button class="panel-note" onClick={() => setNoteOpen(true)}><MessageSquare size={13} /> Add note</button>
          )}
        </div>
      </div>
      <div class="review-tools">
        <select aria-label="Filter review items" value={filter} onChange={(event) => {
          const value = event.currentTarget.value;
          const index = items.findIndex((entry) => {
            const choice = draft.reviews[entry.id]?.choice;
            return value === "all" || (value === "open" ? !choice : choice === choices[Number(value)]);
          });
          if (index >= 0) select(index, value);
        }}>
          <option value="all">All ({items.length})</option>
          <option value="open" disabled={!waiting}>Pending ({waiting})</option>
          {choices.map((choice, i) => {
            const count = items.filter((entry) => draft.reviews[entry.id]?.choice === choice).length;
            return <option key={choice} value={String(i)} disabled={!count}>{choice} ({count})</option>;
          })}
        </select>
        {!locked && (undo && undo.after === draft.reviews ? (
          <button onClick={() => {
            onUpdate({ ...draft, reviews: undo.before });
            setUndo(undefined);
          }}><Undo2 size={12} /> Undo bulk edit</button>
        ) : waiting > 1 && (
          <button title="Apply the first choice to all undecided items" onClick={() => {
            const applied = decideRemaining(panel, draft, choices[0]!);
            setUndo({ before: draft.reviews, after: applied.reviews });
            select(selected, "all");
            onUpdate(applied);
          }}>{choices[0]} remaining ({waiting})</button>
        ))}
      </div>
      <div class="review-strip" aria-label="Review gallery">
        {visible.map(({ entry, index }) => {
          const decision = draft.reviews[entry.id]?.choice;
          return (
            <button key={entry.id} ref={selected === index ? currentThumb : undefined}
              onClick={() => select(index)} aria-current={selected === index ? "true" : undefined}
              title={`${entry.label} · ${decision || "Pending"}`} aria-label={`Review ${entry.label}, ${decision || "pending"}`}>
              {entry.image && <img loading="lazy" src={preview(entry.image, revision)} alt="" />}
              <span>{entry.label}</span>
              {decision && <small class={decision === choices[0] ? "first" : ""}>{decision}</small>}
            </button>
          );
        })}
      </div>
    </section>
  );
}
