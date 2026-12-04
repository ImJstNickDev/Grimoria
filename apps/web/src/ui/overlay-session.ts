export function createOverlaySession() {
  const surfaces = new Set<() => void>();

  return {
    register(close: () => void) {
      surfaces.add(close);
      return () => { surfaces.delete(close); };
    },
    closeTransientSurfaces() {
      for (const close of [...surfaces].reverse()) {
        if (surfaces.has(close)) close();
      }
    },
  };
}

type BackdropPointer = Pick<PointerEvent, 'pointerId' | 'clientX' | 'clientY' | 'button' | 'isPrimary'>;

export function createBackdropDismissal() {
  const tapSlop = 8;
  let pressed: BackdropPointer | undefined;

  function moved(pointer: BackdropPointer, start: BackdropPointer) {
    return Math.hypot(pointer.clientX - start.clientX, pointer.clientY - start.clientY) > tapSlop;
  }

  return {
    start(pointer: BackdropPointer, backdrop: boolean) {
      pressed = backdrop && pointer.isPrimary && pointer.button === 0 ? pointer : undefined;
    },
    move(pointer: BackdropPointer) {
      if (pressed?.pointerId === pointer.pointerId && moved(pointer, pressed)) pressed = undefined;
    },
    cancel(pointer?: BackdropPointer) {
      if (!pointer || pressed?.pointerId === pointer.pointerId) pressed = undefined;
    },
    finish(pointer: BackdropPointer, backdrop: boolean) {
      if (!pressed || pressed.pointerId !== pointer.pointerId) return false;
      const deliberateTap = backdrop && !moved(pointer, pressed);
      pressed = undefined;
      return deliberateTap;
    },
  };
}

export const campaignOverlays = createOverlaySession();
