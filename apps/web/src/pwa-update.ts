export interface PwaUpdateState {
  offlineReady: boolean;
  available: boolean;
  applying: boolean;
  failed: boolean;
}

interface PwaUpdateOptions {
  serviceWorker: ServiceWorkerContainer;
  shell: string;
  isBlocked(): boolean;
  onChange(state: PwaUpdateState): void;
  reload(): void;
}

export function getPwaShellName() {
  return document.querySelector<HTMLMetaElement>('meta[name="grimoria-shell"]')?.content;
}

export function pwaAsset(path: string) {
  const shell = getPwaShellName();
  return shell ? `${path}?grimoria-shell=${shell}` : path;
}

export function createPwaUpdates({ serviceWorker, shell, isBlocked, onChange, reload }: PwaUpdateOptions) {
  let registration: ServiceWorkerRegistration | undefined;
  let candidate: ServiceWorker | null = null;
  let controller: ServiceWorker | null = null;
  let controllingShell: string | undefined;
  let controllerAtApply: ServiceWorker | null = null;
  let applyTimer: ReturnType<typeof setTimeout> | undefined;
  let failed = false;
  let reloading = false;
  let stopped = false;

  function publish() {
    onChange({
      offlineReady: !!controller,
      available: !!controller && (!!registration?.waiting || !!controllingShell && controllingShell !== shell),
      applying: applyTimer !== undefined || reloading,
      failed,
    });
  }

  function clearApplyTimer() {
    clearTimeout(applyTimer);
    applyTimer = undefined;
    controllerAtApply = null;
  }

  function reportShell() {
    controller?.postMessage({ type: 'GRIMORIA_SHELL_STATUS', shell });
  }

  function observeCandidate() {
    const next = registration?.installing ?? registration?.waiting ?? null;
    if (candidate !== next) {
      candidate?.removeEventListener('statechange', observeCandidate);
      candidate = next;
      candidate?.addEventListener('statechange', observeCandidate);
    }
    publish();
  }

  function updateController() {
    if (controller !== serviceWorker.controller) {
      controller = serviceWorker.controller;
      controllingShell = undefined;
    }
    reportShell();
    observeCandidate();
  }

  function reloadTab() {
    clearApplyTimer();
    if (!isBlocked() && !reloading) {
      reloading = true;
      reload();
    }
    publish();
  }

  function receiveMessage({ data, source }: MessageEvent) {
    if (source !== serviceWorker.controller) return;
    if (data?.type === 'GRIMORIA_REPORT_SHELL') {
      updateController();
    } else if (data?.type === 'GRIMORIA_SHELL_STATUS' && typeof data.shell === 'string') {
      controllingShell = data.shell;
      if (applyTimer !== undefined && controller !== controllerAtApply) {
        if (controllingShell !== shell) {
          reloadTab();
          return;
        }
        clearApplyTimer();
      }
      publish();
    }
  }

  async function start() {
    serviceWorker.addEventListener('controllerchange', updateController);
    serviceWorker.addEventListener('message', receiveMessage);
    updateController();
    try {
      const registered = await serviceWorker.register('/sw.js');
      if (stopped) return;
      registration = registered;
      registration.addEventListener('updatefound', observeCandidate);
      updateController();
    } catch {
      // A regular browser tab can still use the server when registration is unavailable.
    }
  }

  function maintain(checkForUpdate: boolean) {
    updateController();
    if (checkForUpdate) void registration?.update().catch(() => undefined);
  }

  function apply() {
    if (stopped || !controller || isBlocked() || applyTimer !== undefined || reloading) return;
    failed = false;
    if (controllingShell && controllingShell !== shell) {
      reloadTab();
      return;
    }
    const waiting = registration?.waiting;
    if (!waiting) return;
    controllerAtApply = controller;
    applyTimer = setTimeout(() => {
      clearApplyTimer();
      failed = true;
      updateController();
    }, 10_000);
    waiting.postMessage({ type: 'GRIMORIA_APPLY_UPDATE' });
    publish();
  }

  function stop() {
    stopped = true;
    clearApplyTimer();
    serviceWorker.removeEventListener('controllerchange', updateController);
    serviceWorker.removeEventListener('message', receiveMessage);
    registration?.removeEventListener('updatefound', observeCandidate);
    candidate?.removeEventListener('statechange', observeCandidate);
  }

  return { start, maintain, apply, stop };
}
