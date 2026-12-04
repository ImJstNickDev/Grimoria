// Reading requires a visible, unobstructed document in the active browser tab.
export function observeReading(
  element: HTMLElement,
  acknowledge: () => Promise<unknown>,
  failed: (error: unknown) => void,
) {
  let visible = false,
    pending = false,
    finished = false,
    disposed = false;
  async function check() {
    const modal = document.querySelector('dialog:modal');
    if (
      disposed ||
      pending ||
      finished ||
      !visible ||
      document.hidden ||
      !element.checkVisibility() ||
      element.closest('[inert]') ||
      (modal && !modal.contains(element))
    )
      return;
    pending = true;
    try {
      await acknowledge();
      finished = true;
    } catch (error) {
      if (!disposed) failed(error);
    } finally {
      pending = false;
    }
  }
  const intersection = new IntersectionObserver((entries) => {
    visible = entries.some((e) => e.isIntersecting);
    if (visible) void check();
  });
  intersection.observe(element);
  document.addEventListener('visibilitychange', check);
  document.addEventListener('close', check, true);
  return () => {
    disposed = true;
    intersection.disconnect();
    document.removeEventListener('visibilitychange', check);
    document.removeEventListener('close', check, true);
  };
}
