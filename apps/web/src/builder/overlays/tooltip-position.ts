export const overlayInset = 8;

export function visibleViewport() {
  const viewport = window.visualViewport;
  return {
    left: viewport?.offsetLeft ?? 0,
    top: viewport?.offsetTop ?? 0,
    width: viewport?.width ?? document.documentElement.clientWidth,
    height: viewport?.height ?? document.documentElement.clientHeight,
  };
}

export function followViewport(update: () => void, followPageScroll: boolean) {
  const viewport = window.visualViewport;
  window.addEventListener('resize', update);
  if (followPageScroll) window.addEventListener('scroll', update, { capture: true, passive: true });
  viewport?.addEventListener('resize', update);
  viewport?.addEventListener('scroll', update);
  return () => {
    window.removeEventListener('resize', update);
    if (followPageScroll) window.removeEventListener('scroll', update, true);
    viewport?.removeEventListener('resize', update);
    viewport?.removeEventListener('scroll', update);
  };
}

function clamp(value: number, min: number, max: number) {
  return Math.max(min, Math.min(value, max));
}

export function placeTooltip(
  anchor: Pick<DOMRect, 'left' | 'right' | 'top' | 'bottom'>,
  tooltip: { width: number; height: number },
  viewport: ReturnType<typeof visibleViewport>,
) {
  const right = viewport.left + viewport.width;
  const bottom = viewport.top + viewport.height;
  if (anchor.right <= viewport.left || anchor.left >= right || anchor.bottom <= viewport.top || anchor.top >= bottom) {
    return null;
  }
  const above = anchor.top - viewport.top - overlayInset * 2;
  const below = bottom - anchor.bottom - overlayInset * 2;
  const side = below >= tooltip.height || below >= above ? 'below' : 'above';
  const center = (Math.max(anchor.left, viewport.left) + Math.min(anchor.right, right)) / 2;
  const left = clamp(center - tooltip.width / 2, viewport.left + overlayInset, right - overlayInset - tooltip.width);
  const top = clamp(
    side === 'above' ? anchor.top - overlayInset - tooltip.height : anchor.bottom + overlayInset,
    viewport.top + overlayInset,
    bottom - overlayInset - tooltip.height,
  );
  const origin = clamp(center - left, overlayInset, tooltip.width - overlayInset);
  return { left, top, side, origin };
}
