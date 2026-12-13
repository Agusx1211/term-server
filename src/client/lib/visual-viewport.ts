const cssPixels = (value: number) => `${Math.round(value * 100) / 100}px`;

export function installVisualViewportCssVars(
  root = document.documentElement,
  view = window,
): () => void {
  const viewport = view.visualViewport;
  const sync = () => {
    // A suspended WebKit view can briefly report zero size during restoration.
    // Keep the last usable layout instead of collapsing the whole workbench.
    if (viewport && (viewport.width <= 0 || viewport.height <= 0)) return;
    root.style.setProperty("--visual-viewport-width", cssPixels(viewport?.width ?? view.innerWidth));
    root.style.setProperty("--visual-viewport-height", cssPixels(viewport?.height ?? view.innerHeight));
    root.style.setProperty("--visual-viewport-left", cssPixels(viewport?.offsetLeft ?? 0));
    root.style.setProperty("--visual-viewport-top", cssPixels(viewport?.offsetTop ?? 0));
  };
  let frame: number | undefined;
  const restore = () => {
    if (view.document?.hidden) return;
    sync();
    if (frame !== undefined) view.cancelAnimationFrame(frame);
    frame = view.requestAnimationFrame(() => {
      frame = undefined;
      sync();
    });
  };

  sync();
  viewport?.addEventListener("resize", sync);
  viewport?.addEventListener("scroll", sync);
  view.addEventListener("resize", sync);
  view.addEventListener("orientationchange", restore);
  view.addEventListener("pageshow", restore);
  view.document?.addEventListener("visibilitychange", restore);

  return () => {
    viewport?.removeEventListener("resize", sync);
    viewport?.removeEventListener("scroll", sync);
    view.removeEventListener("resize", sync);
    view.removeEventListener("orientationchange", restore);
    view.removeEventListener("pageshow", restore);
    view.document?.removeEventListener("visibilitychange", restore);
    if (frame !== undefined) view.cancelAnimationFrame(frame);
  };
}
