import type { Terminal } from "@xterm/xterm";
import type { TerminalStreamState } from "./terminal-stream";

interface ImageSource {
  term: Terminal;
  stream: TerminalStreamState;
  visible: () => boolean;
  detachPreview?: () => void;
}

// A hover preview receives a text checkpoint. When the live pane is here,
// reuse its rendered layer instead of decoding transfers in a second terminal.
const panes = new Map<string, ImageSource>();

export function registerImageSource(id: string, source: ImageSource) {
  panes.set(id, source);
  return () => {
    source.detachPreview?.();
    if (panes.get(id) === source) panes.delete(id);
  };
}

export function previewTerminalImages(id: string, preview: Terminal, stream: TerminalStreamState) {
  const source = panes.get(id);
  const screen = preview.element?.querySelector(".xterm-screen");
  if (!source || !screen) return;
  source.detachPreview?.();
  const { term } = source;
  const overlay = document.createElement("canvas");
  overlay.className = "terminal-preview-images";
  overlay.style.pointerEvents = "none";
  const draw = () => {
    if (source.detachPreview !== dispose) return;
    // Never paint a different scroll position, grid, or output generation
    // over the preview's text while either renderer is catching up.
    const synced = source.visible() && !stream.synchronizing && !source.stream.synchronizing
      && stream.committed !== undefined && stream.committed === source.stream.committed
      && term.cols === preview.cols && term.rows === preview.rows
      && term.buffer.active.type === preview.buffer.active.type
      && term.buffer.active.viewportY === term.buffer.active.baseY;
    const layer = synced && term.element?.querySelector<HTMLCanvasElement>("canvas.xterm-image-layer-top");
    const size = preview.dimensions?.css.canvas;
    if (!layer || !layer.width || !layer.height || !size?.width || !size.height) {
      overlay.remove();
      return;
    }
    if (overlay.width !== size.width) overlay.width = size.width;
    if (overlay.height !== size.height) overlay.height = size.height;
    const context = overlay.getContext("2d");
    if (!context) return;
    context.globalCompositeOperation = "copy";
    context.drawImage(layer, 0, 0, overlay.width, overlay.height);
    if (!overlay.isConnected) screen.appendChild(overlay);
  };
  const sourceRender = term.onRender(draw);
  const previewRender = preview.onRender(draw);
  const dispose = () => {
    if (source.detachPreview !== dispose) return;
    sourceRender.dispose();
    previewRender.dispose();
    overlay.remove();
    source.detachPreview = undefined;
  };
  source.detachPreview = dispose;
  return { draw, dispose };
}
