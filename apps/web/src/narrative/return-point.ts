export type ReturnPoint = {
  x: number;
  y: number;
  focus: HTMLElement | null;
  sheetTab: string | null;
  focusLabel: string | null;
};

export function captureReturnPoint(): ReturnPoint {
  const active = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  let focus = active;
  if (active?.closest('.effects-drawer')) focus = document.querySelector('[data-effects-trigger]');
  return {
    x: window.scrollX,
    y: window.scrollY,
    focus,
    sheetTab: document.querySelector('.sheet-tabs [role="tab"][aria-selected="true"]')?.textContent?.trim() ?? null,
    focusLabel: focus?.getAttribute('aria-label') ?? null,
  };
}

// A replay can finish before the authorized sheet is mounted again.
export function restoreReturnPoint(point: ReturnPoint, signal: AbortSignal) {
  const end = performance.now() + 8000;
  let frame = 0;
  function restore() {
    if (signal.aborted || document.querySelector('.n-dialog[open]')) return;
    if (point.sheetTab) {
      const tabs = Array.from(document.querySelectorAll<HTMLButtonElement>('.sheet-tabs [role="tab"]'));
      const original = tabs.find((tab) => tab.textContent?.trim() === point.sheetTab);
      if (!original && performance.now() < end) {
        frame = requestAnimationFrame(restore);
        return;
      }
      if (original && original.getAttribute('aria-selected') !== 'true') {
        original.click();
        frame = requestAnimationFrame(restore);
        return;
      }
    }
    const original = point.focus?.isConnected && point.focus.checkVisibility() ? point.focus : null;
    const label = point.focusLabel
      ? document.querySelector<HTMLElement>('[aria-label="' + CSS.escape(point.focusLabel) + '"]')
      : null;
    const fallback = document.querySelector<HTMLElement>(
      '.sheet-tabs [aria-selected="true"], #campaign-page-title, .game-sheet-title',
    );
    (original ?? label ?? fallback)?.focus({ preventScroll: true });
    window.scrollTo({ left: point.x, top: point.y, behavior: 'instant' });
  }
  frame = requestAnimationFrame(restore);
  signal.addEventListener('abort', () => cancelAnimationFrame(frame), { once: true });
}
