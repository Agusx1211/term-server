import { preferences } from "../lib/browser-storage";
import { MarkdownPreview } from "./MarkdownPreview";
import { ArtifactPanel } from "./ArtifactPanel";
import { useEffect, useRef, useState } from "preact/hooks";
import { basicSetup, EditorView } from "codemirror";
import { Compartment, EditorState, StateEffect } from "@codemirror/state";
import { LanguageDescription } from "@codemirror/language";
import { languages } from "@codemirror/language-data";
import { oneDark } from "@codemirror/theme-one-dark";
import {
  Bot,
  Copy,
  Download,
  FileAudio,
  FileCode2,
  FileText,
  FileVideo,
  Image,
  LoaderCircle,
  PackageOpen,
  Save,
  Trash2,
  WrapText,
} from "lucide-preact";
import type { FileDocument } from "../../shared/types";
import { api } from "../lib/api";
import type { ArtifactDeleteTarget } from "../lib/artifacts";
import {
  resourceRevision,
  shouldReloadResource,
  type ResourceRevisionsHeld,
  type ResourceTab,
} from "../lib/resources";
import type { ThemeName } from "../lib/terminal-theme";

const LINE_WRAPPING_STORAGE_KEY = "term-server:editor-line-wrapping";

interface ResourceDocumentsProps {
  tabs: ResourceTab[];
  activePath?: string;
  theme: ThemeName;
  reviewTarget?: string;
  onPasteReview: (path: string) => void;
  onPastePanel: (sessionId: string, path: string) => void;
  onDirty: (path: string, dirty: boolean) => void;
  onNotice: (message: string) => void;
  onOpenArtifactSession: (sessionId: string) => void;
  onDeleteArtifact: (artifact: ArtifactDeleteTarget) => Promise<void>;
}

export function ResourceDocuments({
  tabs,
  activePath,
  theme,
  onDirty,
  reviewTarget,
  onPasteReview,
  onPastePanel,
  onNotice,
  onOpenArtifactSession,
  onDeleteArtifact,
}: ResourceDocumentsProps) {
  const [lineWrapping, setLineWrapping] = useState(
    () => preferences.getItem(LINE_WRAPPING_STORAGE_KEY) !== "false",
  );
  const toggleLineWrapping = () => {
    setLineWrapping((current) => {
      const next = !current;
      preferences.setItem(LINE_WRAPPING_STORAGE_KEY, String(next));
      return next;
    });
  };

  return (
    <div class={`resource-documents ${activePath ? "visible" : ""}`} aria-hidden={!activePath}>
      {tabs.map((tab) => (
        <div key={tab.path} class={`resource-document ${activePath === tab.path ? "active" : "cached"}`}>
          {tab.type === "image" ? (
            <ImageDocument
              tab={tab}
              onOpenArtifactSession={onOpenArtifactSession}
              onDeleteArtifact={onDeleteArtifact}
            />
          ) : tab.type === "pdf" ? (
            <PdfDocument
              tab={tab}
              onOpenArtifactSession={onOpenArtifactSession}
              onDeleteArtifact={onDeleteArtifact}
            />
          ) : tab.type === "audio" || tab.type === "video" ? (
            <MediaDocument
              tab={tab}
              kind={tab.type}
              active={activePath === tab.path}
              onOpenArtifactSession={onOpenArtifactSession}
              onDeleteArtifact={onDeleteArtifact}
            />
          ) : (
            <TextResource
              tab={tab}
              onPastePanel={onPastePanel}
              theme={theme}
              lineWrapping={lineWrapping}
              onToggleLineWrapping={toggleLineWrapping}
              reviewTarget={reviewTarget}
              onPasteReview={onPasteReview}
              onDirty={onDirty}
              onNotice={onNotice}
              onOpenArtifactSession={onOpenArtifactSession}
              onDeleteArtifact={onDeleteArtifact}
            />
          )}
        </div>
      ))}
    </div>
  );
}

export default ResourceDocuments;

function ImageDocument({
  tab,
  onOpenArtifactSession,
  onDeleteArtifact,
}: {
  tab: ResourceTab;
  onOpenArtifactSession: (sessionId: string) => void;
  onDeleteArtifact: (artifact: ArtifactDeleteTarget) => Promise<void>;
}) {
  const [failed, setFailed] = useState(false);
  const isArtifact = Boolean(tab.artifact);
  const Icon = isArtifact ? PackageOpen : Image;
  useEffect(() => setFailed(false), [tab.modifiedAt]);
  return (
    <section class={`image-document ${isArtifact ? "artifact-document" : ""}`}>
      <header class="resource-document-header">
        <Icon size={14} />
        <span>{isArtifact ? tab.name : tab.path}</span>
        <ArtifactOriginAction tab={tab} onOpen={onOpenArtifactSession} />
        <em>{isArtifact ? "Artifact" : tab.mime}</em>
        <DownloadAction tab={tab} />
        <ArtifactDeleteAction tab={tab} onDelete={onDeleteArtifact} />
      </header>
      <div class="image-canvas">
        {failed ? (
          <div class="resource-error">Unable to render this image.</div>
        ) : (
          <img
            src={`${api.previewFileUrl({ path: tab.path })}&version=${tab.modifiedAt}`}
            alt={tab.name}
            onError={() => setFailed(true)}
          />
        )}
      </div>
    </section>
  );
}

function PdfDocument({
  tab,
  onOpenArtifactSession,
  onDeleteArtifact,
}: {
  tab: ResourceTab;
  onOpenArtifactSession: (sessionId: string) => void;
  onDeleteArtifact: (artifact: ArtifactDeleteTarget) => Promise<void>;
}) {
  const isArtifact = Boolean(tab.artifact);
  return (
    <section class={`pdf-document ${isArtifact ? "artifact-document" : ""}`}>
      <header class="resource-document-header">
        {isArtifact ? <PackageOpen size={14} /> : <FileText size={14} />}
        <span>{isArtifact ? tab.name : tab.path}</span>
        <ArtifactOriginAction tab={tab} onOpen={onOpenArtifactSession} />
        <em>{isArtifact ? "Artifact · PDF" : tab.mime}</em>
        <DownloadAction tab={tab} />
        <ArtifactDeleteAction tab={tab} onDelete={onDeleteArtifact} />
      </header>
      <iframe
        class="pdf-preview"
        src={api.previewFileUrl({ path: tab.path })}
        title={`PDF preview of ${tab.name}`}
      />
    </section>
  );
}

/**
 * The built-in audio and video players. Hidden tabs stay mounted so their
 * state survives, which would leave a playing file audible behind another
 * tab, so the player pauses whenever its tab is not the one on screen.
 */
function MediaDocument({
  tab,
  kind,
  active,
  onOpenArtifactSession,
  onDeleteArtifact,
}: {
  tab: ResourceTab;
  kind: "audio" | "video";
  active: boolean;
  onOpenArtifactSession: (sessionId: string) => void;
  onDeleteArtifact: (artifact: ArtifactDeleteTarget) => Promise<void>;
}) {
  const player = useRef<HTMLMediaElement>(null);
  const [failed, setFailed] = useState(false);
  const isArtifact = Boolean(tab.artifact);
  const Icon = isArtifact ? PackageOpen : kind === "video" ? FileVideo : FileAudio;
  useEffect(() => setFailed(false), [tab.modifiedAt]);
  useEffect(() => {
    if (!active) player.current?.pause();
  }, [active]);
  const src = `${api.previewFileUrl({ path: tab.path })}&version=${tab.modifiedAt}`;
  return (
    <section class={`media-document ${isArtifact ? "artifact-document" : ""}`}>
      <header class="resource-document-header">
        <Icon size={14} />
        <span>{isArtifact ? tab.name : tab.path}</span>
        <ArtifactOriginAction tab={tab} onOpen={onOpenArtifactSession} />
        <em>{isArtifact ? `Artifact · ${kind}` : tab.mime}</em>
        <DownloadAction tab={tab} />
        <ArtifactDeleteAction tab={tab} onDelete={onDeleteArtifact} />
      </header>
      <div class={`media-stage ${kind}`}>
        {failed ? (
          <div class="resource-error">
            This browser cannot play this {kind}. Download it to open it in another player.
          </div>
        ) : kind === "video" ? (
          <video
            ref={player as { current: HTMLVideoElement | null }}
            key={src}
            src={src}
            controls
            playsInline
            preload="metadata"
            aria-label={`Video player for ${tab.name}`}
            onError={() => setFailed(true)}
          />
        ) : (
          <div class="audio-player">
            <FileAudio size={44} strokeWidth={1.25} />
            <strong>{tab.name}</strong>
            <audio
              ref={player as { current: HTMLAudioElement | null }}
              key={src}
              src={src}
              controls
              preload="metadata"
              aria-label={`Audio player for ${tab.name}`}
              onError={() => setFailed(true)}
            />
          </div>
        )}
      </div>
    </section>
  );
}

function DownloadAction({ tab }: { tab: ResourceTab }) {
  return (
    <a
      class="resource-editor-action resource-download"
      href={api.downloadFileUrl({ path: tab.path })}
      download={tab.name}
      aria-label={`Download ${tab.name}`}
      title={`Download ${tab.name}`}
    >
      <Download size={13} />
      <span>Download</span>
    </a>
  );
}

interface TextDocumentProps {
  tab: ResourceTab;
  theme: ThemeName;
  lineWrapping: boolean;
  onToggleLineWrapping: () => void;
  reviewTarget?: string;
  onPasteReview: (path: string) => void;
  onDirty: (path: string, dirty: boolean) => void;
  onNotice: (message: string) => void;
  onOpenArtifactSession: (sessionId: string) => void;
  onDeleteArtifact: (artifact: ArtifactDeleteTarget) => Promise<void>;
}

function TextResource({ onPastePanel, ...props }: TextDocumentProps & Pick<ResourceDocumentsProps, "onPastePanel">) {
  const { tab, onNotice, onOpenArtifactSession, onDeleteArtifact } = props;
  const [mode, setMode] = useState<"panel" | "source">("panel");
  const origin = tab.artifact;
  if (mode === "source" || !origin?.panel || tab.dirty) {
    return <TextDocument {...props} onPanel={origin?.panel ? () => setMode("panel") : undefined} />;
  }
  return (
    <section class="text-document artifact-document">
      <header class="resource-document-header">
        <PackageOpen size={14} />
        <span>{tab.name}</span>
        <ArtifactOriginAction tab={tab} onOpen={onOpenArtifactSession} />
        <em>Panel</em>
        <button class="resource-editor-action" onClick={() => setMode("source")}>Edit source</button>
        <DownloadAction tab={tab} />
        <ArtifactDeleteAction tab={tab} onDelete={onDeleteArtifact} />
      </header>
      <ArtifactPanel
        sessionId={origin.sessionId} id={origin.id} summary={origin.panel}
        onNotice={onNotice} onPaste={(path) => onPastePanel(origin.sessionId, path)}
      />
    </section>
  );
}

function TextDocument({
  tab,
  onPanel,
  theme,
  lineWrapping,
  onToggleLineWrapping,
  onDirty,
  reviewTarget,
  onPasteReview,
  onNotice,
  onOpenArtifactSession,
  onDeleteArtifact,
}: TextDocumentProps & { onPanel?: () => void }) {
  const host = useRef<HTMLDivElement>(null);
  const editor = useRef<EditorView>();
  const lineWrappingConfig = useRef(new Compartment());
  const content = useRef("");
  const savedContent = useRef("");
  const version = useRef("");
  const saveCurrent = useRef<() => Promise<void>>(async () => undefined);
  const held = useRef<ResourceRevisionsHeld>({ loaded: "", saved: "" });
  const [document, setDocument] = useState<FileDocument>();
  const [language, setLanguage] = useState("Plain Text");
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const isArtifact = Boolean(tab.artifact);

  const markdown = /\.(?:md|markdown)$/i.test(tab.name);
  const [preview, setPreview] = useState(markdown);
  const [reloadRequest, setReloadRequest] = useState(0);
  const reloadSource = () => {
    if (tab.dirty) return;
    held.current = { loaded: "", saved: "" };
    setReloadRequest((count) => count + 1);
  };

  // Reload the buffer when the tab points at a revision it does not hold yet.
  // The content is pushed into the live editor rather than remounting it: the
  // host element stays in the DOM for the lifetime of the tab, so a reload can
  // never leave the pane showing an empty editor.
  useEffect(() => {
    if (!shouldReloadResource(tab, held.current)) {
      if (!tab.dirty) held.current.loaded = resourceRevision(tab);
      return;
    }
    const revision = resourceRevision(tab);
    let cancelled = false;
    setLoading(true);
    setError("");
    void api.readFile({ path: tab.path }).then((next) => {
      if (cancelled) return;
      const view = editor.current;
      if (content.current !== savedContent.current) {
        // Editing started while the read was in flight. Keep the user's buffer
        // and let the next save resolve the conflict against the stored version;
        // the revision stays unheld so it is picked up once the buffer is clean.
        setLoading(false);
        return;
      }
      held.current.loaded = revision;
      const changed = content.current !== next.content;
      content.current = next.content;
      savedContent.current = next.content;
      version.current = next.version;
      if (view && changed) {
        view.dispatch({
          changes: { from: 0, to: view.state.doc.length, insert: next.content },
        });
      }
      setDocument(next);
      setLoading(false);
    }).catch((reason) => {
      if (cancelled) return;
      setError(reason instanceof Error ? reason.message : "Unable to open file");
      setLoading(false);
    });
    return () => {
      cancelled = true;
    };
  }, [tab.path, tab.modifiedAt, tab.dirty, reloadRequest]);

  const save = async () => {
    if (!document || saving) return;
    setSaving(true);
    setError("");
    try {
      const saved = await api.saveFile({
        path: tab.path,
        content: content.current,
        version: version.current,
      });
      version.current = saved.version;
      savedContent.current = saved.content;
      // The save already returned the stored content, and the artifact poll
      // reports this modification time moments later; neither is worth a reload.
      held.current.saved = resourceRevision({ path: tab.path, modifiedAt: saved.modifiedAt });
      setDocument(saved);
      onDirty(tab.path, content.current !== saved.content);
      onNotice(`Saved ${tab.name}`);
    } catch (reason) {
      const message = reason instanceof Error ? reason.message : "Unable to save file";
      setError(message);
      onNotice(message);
    } finally {
      setSaving(false);
    }
  };
  saveCurrent.current = save;

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(content.current);
      onNotice(`Copied ${tab.name}`);
    } catch {
      onNotice("Clipboard access was denied");
    }
  };

  useEffect(() => {
    if (!host.current || !document) return;
    const startContent = content.current;
    const description = LanguageDescription.matchFilename(languages, tab.name);
    setLanguage(description?.name ?? "Plain Text");
    const view = new EditorView({
      parent: host.current,
      state: EditorState.create({
        doc: startContent,
        extensions: [
          basicSetup,
          ...(theme === "dark" ? [oneDark] : []),
          lineWrappingConfig.current.of(lineWrapping ? EditorView.lineWrapping : []),
          EditorView.theme({
            "&": {
              height: "100%",
              backgroundColor: isArtifact ? "var(--artifact-surface)" : "var(--editor)",
              color: "var(--foreground)",
            },
            ".cm-scroller": { fontFamily: "SFMono-Regular, Consolas, Liberation Mono, Menlo, monospace", fontSize: "12.5px", lineHeight: "1.48" },
            ".cm-gutters": {
              backgroundColor: isArtifact ? "var(--artifact-surface-raised)" : "var(--panel)",
              color: "var(--subtle)",
              borderRight: `1px solid ${isArtifact ? "color-mix(in srgb, var(--artifact) 35%, var(--border))" : "var(--border)"}`,
            },
            ".cm-activeLine, .cm-activeLineGutter": {
              backgroundColor: `color-mix(in srgb, ${isArtifact ? "var(--artifact)" : "var(--accent)"} 7%, transparent)`,
            },
          }),
          EditorView.updateListener.of((update) => {
            if (!update.docChanged) return;
            content.current = update.state.doc.toString();
            onDirty(tab.path, content.current !== savedContent.current);
          }),
          EditorView.domEventHandlers({
            keydown(event) {
              if ((event.ctrlKey || event.metaKey) && !event.shiftKey && event.key.toLowerCase() === "s") {
                event.preventDefault();
                void saveCurrent.current();
                return true;
              }
              return false;
            },
          }),
        ],
      }),
    });
    editor.current = view;
    if (description) {
      void description.load().then((support) => {
        if (editor.current === view) view.dispatch({ effects: StateEffect.appendConfig.of(support) });
      }).catch(() => setLanguage("Plain Text"));
    }
    return () => {
      content.current = view.state.doc.toString();
      view.destroy();
      if (editor.current === view) editor.current = undefined;
    };
  }, [document?.path, tab.name, tab.path, isArtifact, theme]);

  useEffect(() => {
    editor.current?.dispatch({
      effects: lineWrappingConfig.current.reconfigure(lineWrapping ? EditorView.lineWrapping : []),
    });
  }, [lineWrapping]);

  return (
    <section class={`text-document ${isArtifact ? "artifact-document" : ""}`}>
      <header class="resource-document-header">
        {isArtifact ? <PackageOpen size={14} /> : <FileCode2 size={14} />}
        <span>{isArtifact ? tab.name : tab.path}</span>
        <ArtifactOriginAction tab={tab} onOpen={onOpenArtifactSession} />
        <em>{isArtifact ? `Artifact · ${language}` : language}</em>
        {markdown && <button class="resource-editor-action" onClick={() => setPreview(!preview)}>
          {preview ? "Edit source" : "Preview"}
        </button>}
        {onPanel && (
          <button class="resource-editor-action" onClick={onPanel}
            disabled={tab.dirty || saving || document?.version !== tab.artifact?.panel?.revision}
            title="Preview the saved panel">Preview</button>
        )}
        <DownloadAction tab={tab} />
        <button
          class="resource-editor-action resource-copy"
          onClick={() => void copy()}
          disabled={loading}
          aria-label={`Copy ${tab.name}`}
          title={`Copy ${tab.name}`}
        >
          <Copy size={13} />
          <span>Copy</span>
        </button>
        <button
          class={`resource-editor-action resource-wrap ${lineWrapping ? "active" : ""}`}
          onClick={onToggleLineWrapping}
          aria-label={`${lineWrapping ? "Disable" : "Enable"} line wrapping`}
          aria-pressed={lineWrapping}
          title={`${lineWrapping ? "Disable" : "Enable"} line wrapping`}
        >
          <WrapText size={13} />
          <span>Wrap</span>
        </button>
        <button
          class="resource-editor-action resource-save"
          onClick={() => void save()}
          disabled={loading || saving || !tab.dirty}
        >
          {saving ? <LoaderCircle class="spin" size={13} /> : <Save size={13} />}
          Save
        </button>
        <ArtifactDeleteAction tab={tab} onDelete={onDeleteArtifact} />
      </header>
      <div class="text-document-body">
        {error && <div key="error" class="resource-error">{error}</div>}
        <div key="editor" ref={host} class="code-editor" style={preview ? { display: "none" } : undefined} />
        {markdown && document && <MarkdownPreview
          visible={preview}
          file={document}
          content={preview ? content.current : document.content}
          dirty={tab.dirty}
          reloadSource={reloadSource}
          reviewTarget={reviewTarget}
          onPasteReview={onPasteReview}
        />}
        {loading && (
          <div key="loading" class="resource-loading loading-overlay">
            <LoaderCircle class="spin" size={16} /> Loading {tab.name}…
          </div>
        )}
      </div>
    </section>
  );
}

function ArtifactOriginAction({
  tab,
  onOpen,
}: {
  tab: ResourceTab;
  onOpen: (sessionId: string) => void;
}) {
  if (!tab.artifact) return null;
  const label = tab.artifact.agentKind
    ? `${tab.artifact.agentKind} · ${tab.artifact.terminalName}`
    : tab.artifact.terminalName;
  return (
    <button
      class="artifact-origin"
      onClick={() => onOpen(tab.artifact!.sessionId)}
      title={`Return to ${label}`}
    >
      <Bot size={12} />
      <span>{label}</span>
    </button>
  );
}

function ArtifactDeleteAction({
  tab,
  onDelete,
}: {
  tab: ResourceTab;
  onDelete: (artifact: ArtifactDeleteTarget) => Promise<void>;
}) {
  const [deleting, setDeleting] = useState(false);
  const artifact = tab.artifact;
  if (!artifact) return null;

  const remove = async () => {
    if (deleting) return;
    setDeleting(true);
    try {
      await onDelete({
        id: artifact.id,
        sessionId: artifact.sessionId,
        name: tab.name,
        path: tab.path,
      });
    } finally {
      setDeleting(false);
    }
  };

  return (
    <button
      class="resource-editor-action resource-delete"
      onClick={() => void remove()}
      disabled={deleting}
      aria-label={`Delete ${tab.name}`}
      title={`Delete ${tab.name}`}
    >
      {deleting ? <LoaderCircle class="spin" size={13} /> : <Trash2 size={13} />}
      <span>Delete</span>
    </button>
  );
}
