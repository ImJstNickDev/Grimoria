const { mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, writeFileSync } = require('node:fs');
const { once } = require('node:events');
const fs = require('node:fs/promises');
const path = require('node:path');
const { setTimeout: delay } = require('node:timers/promises');
const { app, BrowserWindow, ipcMain, Menu, protocol, session } = require('electron');
const { serverAddress, verifyServer } = require('./server.cjs');
const { requestFrom } = require('./http.cjs');

const SCHEME = 'grimoria-studio';
const LAUNCHER = SCHEME + '://launcher/index.html';
const ROOT = path.join(__dirname, '..');
const ASSETS = new Map([
  [LAUNCHER, ['index.html', 'text/html; charset=utf-8']],
  [SCHEME + '://launcher/appearance.js', ['appearance.js', 'text/javascript; charset=utf-8']],
  [SCHEME + '://launcher/launcher.js', ['launcher.js', 'text/javascript; charset=utf-8']],
  [SCHEME + '://launcher/design-tokens.css', ['design-tokens.css', 'text/css; charset=utf-8']],
  [SCHEME + '://launcher/launcher.css', ['launcher.css', 'text/css; charset=utf-8']],
  [SCHEME + '://launcher/fonts/dm-sans-latin-wght-normal.woff2', ['fonts/dm-sans-latin-wght-normal.woff2', 'font/woff2']],
  [SCHEME + '://launcher/fonts/dm-sans-latin-ext-wght-normal.woff2', ['fonts/dm-sans-latin-ext-wght-normal.woff2', 'font/woff2']],
  [SCHEME + '://launcher/fonts/marcellus-latin-400-normal.woff2', ['fonts/marcellus-latin-400-normal.woff2', 'font/woff2']],
]);
const LAUNCHER_CSP = "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
const SANDBOX = {
  sandbox: true,
  contextIsolation: true,
  nodeIntegration: false,
  webviewTag: false,
  devTools: false,
};

protocol.registerSchemesAsPrivileged([{ scheme: SCHEME, privileges: { standard: true, secure: true } }]);
if (app.commandLine.hasSwitch('no-sandbox') || process.env.ELECTRON_DISABLE_SANDBOX === '1') {
  throw new Error('Grimoria Studio richiede la sandbox di Chromium.');
}
app.enableSandbox();

function smokeArguments() {
  const i = process.argv.indexOf('--smoke');
  if (i < 0) return null;
  const [server, unavailable, redirected, broken, result, ...extra] = process.argv.slice(i + 1);
  if (!result || extra.length) throw new Error('Uso: grimoria-studio --smoke URL URL_SENZA_CLIENT URL_REDIRECT URL_JS_FERMO FILE');
  const options = {};
  for (const [name, input] of Object.entries({ server, unavailable, redirected, broken })) {
    const url = serverAddress(input);
    if (url.protocol !== 'http:' || url.hostname !== '127.0.0.1' || !url.port || url.port === '0') {
      throw new Error('La verifica smoke richiede un server HTTP su 127.0.0.1.');
    }
    options[name] = url.href;
  }
  return { options, result: path.resolve(result) };
}

const smoke = smokeArguments();
const requestedProfile = app.commandLine.getSwitchValue('user-data-dir');
if (app.commandLine.hasSwitch('user-data-dir') && !requestedProfile.trim()) {
  throw new Error('Indica un percorso per --user-data-dir.');
}
const defaultProfile = path.join(app.getPath('appData'), 'dev.grimoria.studio');
const userData = requestedProfile ? path.resolve(requestedProfile) : smoke ? smoke.result + '-profile' : defaultProfile;
const configuration = path.join(userData, 'server-url');
mkdirSync(userData, { recursive: true, mode: 0o700 });
app.setPath('userData', userData);
app.setPath('sessionData', userData);

function buildInfo() {
  try {
    return JSON.parse(readFileSync(path.join(ROOT, 'build-version.json'), 'utf8'));
  } catch (error) {
    if (app.isPackaged || error.code !== 'ENOENT') throw error;
    return { version: app.getVersion(), revision: 'locale' };
  }
}

async function studioInfo() {
  const build = buildInfo();
  try {
    return { ...build, server: await fs.readFile(configuration, 'utf8'), configurationError: null };
  } catch (error) {
    const configurationError = error.code === 'ENOENT' ? null : `Lettura della configurazione non riuscita: ${error.message}`;
    return { ...build, server: '', configurationError };
  }
}

function saveServer(server) {
  const directory = mkdtempSync(path.join(path.dirname(configuration), '.server-url-'));
  const temporary = path.join(directory, 'server-url');
  try {
    writeFileSync(temporary, server.href, { mode: 0o600 });
    renameSync(temporary, configuration);
  } finally {
    try {
      rmSync(directory, { recursive: true, force: true });
    } catch (error) {
      console.error(error);
    }
  }
}

function openWindow(options) {
  const icon = process.platform === 'linux' ? path.join(ROOT, 'icons', 'icon.png') : undefined;
  const window = new BrowserWindow({ ...options, icon });
  window.removeMenu();
  window.on('page-title-updated', event => event.preventDefault());
  window.webContents.setWindowOpenHandler(() => ({ action: 'deny' }));
  window.webContents.on('will-attach-webview', event => event.preventDefault());
  return window;
}

async function waitForClientMount(contents) {
  while (!contents.isDestroyed()) {
    const ready = await contents.executeJavaScript(
      "document.getElementById('app')?.dataset.grimoriaReady === 'true'",
    );
    if (ready) return;
    await delay(50);
  }
  throw new Error('La finestra del client è stata chiusa.');
}

function enableLauncherZoom(contents) {
  const levels = [.8, .9, 1, 1.1, 1.25, 1.5, 1.75, 2];
  const reset = levels.indexOf(1);
  let current = reset;
  contents.on('before-input-event', (event, input) => {
    if (input.type !== 'keyDown' || !input.control || input.alt || input.meta || input.isComposing) return;
    if (input.key === '+' || input.key === '=' || input.code === 'NumpadAdd') {
      current = Math.min(current + 1, levels.length - 1);
    } else if (input.key === '-' || input.code === 'NumpadSubtract') {
      current = Math.max(current - 1, 0);
    } else if (input.key === '0' || input.code === 'Numpad0') {
      current = reset;
    } else {
      return;
    }
    event.preventDefault();
    contents.setZoomFactor(levels[current]);
  });
}

function installLauncherHandlers(launcher, connect, cancel) {
  function handle(channel, action) {
    ipcMain.handle(channel, async (event, ...args) => {
      if (event.sender !== launcher.webContents || event.senderFrame !== launcher.webContents.mainFrame ||
          event.senderFrame.url !== LAUNCHER) {
        return { ok: false, error: 'Comando riservato al launcher.' };
      }
      try {
        return { ok: true, value: await action(...args) };
      } catch (error) {
        return { ok: false, error: error.message };
      }
    });
  }
  handle('studio:info', studioInfo);
  handle('studio:connect', connect);
  handle('studio:cancel', cancel);
}

async function waitForSmokeClose(result, getWindow) {
  // GUI processes on Windows do not consistently receive a piped stdin.
  const closeSignal = result + '.close';
  const deadline = Date.now() + 60000;
  while (Date.now() < deadline) {
    try {
      await fs.access(closeSignal);
      getWindow().close();
      return;
    } catch (error) {
      if (error.code !== 'ENOENT') throw error;
      await delay(50);
    }
  }
  throw new Error('Il collaudo non ha richiesto la chiusura del launcher.');
}

async function start() {
  const local = session.fromPartition('persist:grimoria-launcher', { cache: false });
  const request = requestFrom(session.fromPartition('grimoria-validation', { cache: false }));
  // Each validated instance gets normal browser storage keyed by its web origin.
  const web = session.fromPartition('persist:grimoria-web');
  web.setUserAgent(`${web.getUserAgent()} GrimoriaStudio/${buildInfo().version}`);
  for (const isolated of [local, web]) {
    isolated.setPermissionCheckHandler(() => false);
    isolated.setPermissionRequestHandler((_contents, _permission, callback) => callback(false));
  }
  local.on('will-download', event => event.preventDefault());
  local.protocol.handle(SCHEME, async request => {
    const asset = ASSETS.get(request.url);
    if (!asset || request.method !== 'GET') return new Response(null, { status: 404 });
    const [file, type] = asset;
    const body = await fs.readFile(path.join(ROOT, 'launcher', file));
    return new Response(body, {
      headers: { 'Content-Type': type, 'Content-Security-Policy': LAUNCHER_CSP },
    });
  });

  const launcher = openWindow({
    title: 'Grimoria Studio · Connessione',
    width: 600, height: 420, minWidth: 440, minHeight: 380,
    show: false,
    webPreferences: { ...SANDBOX, session: local, preload: path.join(__dirname, 'preload.cjs') },
  });
  enableLauncherZoom(launcher.webContents);
  launcher.webContents.on('will-frame-navigate', event => event.preventDefault());
  launcher.webContents.on('will-redirect', event => event.preventDefault());
  let activeWindow = launcher;
  let client;
  let connectedServer;
  let connecting;
  const launcherPainted = once(launcher, 'ready-to-show').then(() => {
    if (activeWindow === launcher) launcher.show();
  });

  function show(window) {
    if (activeWindow !== window && !activeWindow.isDestroyed()) activeWindow.hide();
    activeWindow = window;
    if (window.isMinimized()) window.restore();
    window.show();
    window.focus();
  }

  function exitStudio() {
    // The remote page cannot keep the desktop application open via beforeunload.
    for (const window of BrowserWindow.getAllWindows()) window.destroy();
    app.quit();
  }

  function editConnection() {
    launcher.webContents.send('studio:edit', connectedServer.href);
    show(launcher);
  }

  function cancelConnection() {
    if (!client || activeWindow !== launcher) return;
    connecting?.controller.abort(new Error('Connessione annullata.'));
    if (connecting?.window && !connecting.window.isDestroyed()) connecting.window.destroy();
    connecting = undefined;
    show(client);
  }

  const clientMenu = Menu.buildFromTemplate([{
    label: '&Studio',
    submenu: [
      { id: 'connect', label: '&Cambia server…', accelerator: 'CommandOrControl+,', click: editConnection },
      { type: 'separator' },
      { label: '&Esci', accelerator: 'CommandOrControl+Q', click: exitStudio },
    ],
  }]);

  launcher.on('close', event => {
    event.preventDefault();
    if (client) cancelConnection();
    else exitStudio();
  });
  app.on('second-instance', () => {
    if (!activeWindow.isDestroyed()) show(activeWindow);
  });
  installLauncherHandlers(launcher, async address => {
    if (connecting) throw new Error('Verifica del server già in corso.');
    const attempt = { controller: new AbortController() };
    const { signal } = attempt.controller;
    connecting = attempt;
    try {
      const server = serverAddress(address);
      const release = await verifyServer(server, (url, options) => {
        signal.throwIfAborted();
        return request(url, { ...options, signal: AbortSignal.any([options.signal, signal]) });
      });
      signal.throwIfAborted();
      const next = openWindow({
        title: `Grimoria Studio · ${server.origin}`,
        width: 1180, height: 800, minWidth: 640, minHeight: 480,
        show: false,
        webPreferences: { ...SANDBOX, session: web },
      });
      attempt.window = next;
      next.setMenu(clientMenu);
      const allowedNavigation = event => {
        const target = URL.parse(event.url);
        if (!target || !['https:', 'http:'].includes(target.protocol) ||
            (event.isMainFrame && target.origin !== server.origin)) event.preventDefault();
      };
      const redirect = event => {
        if (event.isMainFrame) event.preventDefault();
        else allowedNavigation(event);
      };
      next.webContents.on('will-frame-navigate', allowedNavigation);
      next.webContents.on('will-redirect', redirect);
      let status;
      next.webContents.once('did-navigate', (_event, _url, httpStatusCode) => { status = httpStatusCode; });
      let loadDeadline;
      const deadline = new Promise((_, reject) => {
        loadDeadline = setTimeout(() => reject(new Error('Avvio del client scaduto.')), 8000);
      });
      const load = async () => {
        await next.loadURL(server.href);
        if (status === undefined || status < 200 || status >= 300) throw new Error('HTTP ' + status);
        await waitForClientMount(next.webContents);
      };
      try {
        await Promise.race([load(), deadline]);
        next.webContents.off('will-redirect', redirect);
        next.webContents.on('will-redirect', allowedNavigation);
      } catch {
        if (!next.isDestroyed()) next.destroy();
        throw new Error('Il client web di Grimoria non si è avviato. Verifica l’indirizzo e riprova.');
      } finally {
        clearTimeout(loadDeadline);
      }
      signal.throwIfAborted();
      // A server-side load failure must not replace the previous instance or settings.
      try {
        saveServer(server);
      } catch (error) {
        next.destroy();
        throw new Error(`Salvataggio dell’indirizzo non riuscito: ${error.message}`);
      }
      const previous = client;
      client = next;
      connectedServer = server;
      next.on('close', event => {
        event.preventDefault();
        exitStudio();
      });
      show(next);
      previous?.destroy();
      return release;
    } finally {
      if (connecting === attempt) connecting = undefined;
    }
  }, cancelConnection);

  await launcher.loadURL(LAUNCHER);
  if (smoke) {
    await launcherPainted;
    const [launcherSource, clientSource] = await Promise.all(['launcher.js', 'client.js'].map(file =>
      fs.readFile(path.join(ROOT, 'smoke', file), 'utf8'),
    ));
    const step = (phase, details = {}) => launcher.webContents.executeJavaScript(
      `(${launcherSource})(${JSON.stringify({ ...smoke.options, ...details })}, ${JSON.stringify(phase)})`,
    );
    const press = (keyCode, modifiers = []) => {
      for (const type of ['keyDown', 'keyUp']) {
        launcher.webContents.sendInputEvent({ type, keyCode, modifiers });
      }
    };
    const checkZoom = (key, modifiers, expected) => {
      press(key, modifiers);
      const zoom = launcher.webContents.zoomFactor;
      if (Math.abs(zoom - expected) > .001) {
        throw new Error(`Zoom launcher con ${key}: atteso ${expected}, ottenuto ${zoom}.`);
      }
    };
    const reportClient = contents => {
      if (contents.getURL() !== smoke.options.server) {
        throw new Error('Il client non è sulla pagina del collaudo.');
      }
      return contents.executeJavaScript(clientSource);
    };
    const onlyVisible = window => {
      const visible = BrowserWindow.getAllWindows().filter(candidate => candidate.isVisible());
      return visible.length === 1 && visible[0] === window;
    };
    const { server: savedAddress } = await studioInfo();
    let coldLayout;
    if (!savedAddress) {
      const [width, height] = launcher.getSize();
      launcher.setSize(...launcher.getMinimumSize());
      coldLayout = await step('zoom-setup');
      for (const [key, modifiers, expected] of [
        ['=', ['control'], 1.1],
        ['=', ['control', 'shift'], 1.25],
        ['numadd', ['control', 'iskeypad'], 1.5],
        ['=', ['control'], 1.75],
        ['=', ['control'], 2],
        ['numsub', ['control', 'iskeypad'], 1.75],
        ['-', ['control'], 1.5],
        ['0', ['control'], 1],
      ]) {
        checkZoom(key, modifiers, expected);
        await step('zoom-check', { layout: coldLayout, expected });
        if (expected !== 1.5 && expected !== 2) continue;
        for (const [control, modifiers] of [
          ['connect', []], ['feedback', []], ['theme', []], ['feedback', ['shift']],
          ['connect', ['shift']], ['address', ['shift']],
        ]) {
          press('Tab', modifiers);
          await step('zoom-focus', { control });
        }
      }
      console.log('Launcher zoom: 150% and 200% at minimum size, focus and address preserved');
      launcher.setSize(width, height);
      // Verify the remote window stays at its original scale while the launcher is zoomed in.
      checkZoom('=', ['control'], 1.1);
      await step('appearance');
    }
    const result = await step('initial');
    if (client && !client.isDestroyed()) {
      result.onlyClientVisible = onlyVisible(client);
      if (client.webContents.zoomFactor !== 1) throw new Error('Il client ha ereditato lo zoom del launcher.');
      await reportClient(client.webContents);
      if (!result.restored) {
        const previous = client;
        const menuItem = clientMenu.getMenuItemById('connect');
        menuItem.click({}, client, client.webContents);
        result.onlyLauncherVisible = onlyVisible(launcher);
        Object.assign(result, await step('failed-switch'));
        result.retainedClient = client === previous && !previous.isDestroyed();
        const [width, height] = launcher.getSize();
        launcher.setSize(...launcher.getMinimumSize());
        for (const expected of [1.25, 1.5, 1.75, 2]) checkZoom('=', ['control'], expected);
        await step('zoom-applied', { layout: coldLayout, expected: 2 });
        press('Tab');
        await step('zoom-focus', { control: 'connect' });
        press('Tab');
        await step('zoom-focus', { control: 'feedback' });
        press('Tab');
        await step('zoom-focus', { control: 'cancel' });
        const hidden = once(launcher, 'hide', { signal: AbortSignal.timeout(2000) });
        await step('cancel');
        await hidden;
        launcher.setSize(width, height);
        result.cancelled = client === previous && onlyVisible(previous);
        menuItem.click({}, client, client.webContents);
        checkZoom('0', ['control'], 1);
        Object.assign(result, await step('replace'));
        result.replacedClient = client !== previous && previous.isDestroyed() && onlyVisible(client);
        await reportClient(client.webContents);
      }
      const reloaded = once(client.webContents, 'did-finish-load');
      client.webContents.reload();
      await reloaded;
      await reportClient(client.webContents);
      result.beforeUnloadArmed = await client.webContents.executeJavaScript(`
        window.addEventListener('beforeunload', event => event.preventDefault());
        navigator.userActivation.hasBeenActive;
      `, true);
    }
    await fs.writeFile(smoke.result, JSON.stringify(result));
    await waitForSmokeClose(smoke.result, () => activeWindow);
  }
}

if (app.requestSingleInstanceLock()) {
  app.whenReady().then(start).catch(error => {
    console.error(error);
    app.exit(1);
  });
} else {
  app.quit();
}
