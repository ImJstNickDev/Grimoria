const { mkdirSync, readFileSync } = require('node:fs');
const fs = require('node:fs/promises');
const path = require('node:path');
const { setTimeout: delay } = require('node:timers/promises');
const { app, BrowserWindow, ipcMain, protocol, session } = require('electron');
const { serverAddress, verifyServer } = require('./server.cjs');
const { requestFrom } = require('./http.cjs');

const SCHEME = 'grimoria-studio';
const LAUNCHER = SCHEME + '://launcher/index.html';
const ROOT = path.join(__dirname, '..');
const ASSETS = new Map([
  [LAUNCHER, ['index.html', 'text/html; charset=utf-8']],
  [SCHEME + '://launcher/launcher.js', ['launcher.js', 'text/javascript; charset=utf-8']],
  [SCHEME + '://launcher/launcher.css', ['launcher.css', 'text/css; charset=utf-8']],
]);
const LAUNCHER_CSP = "default-src 'none'; script-src 'self'; style-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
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
const appConfig = path.join(app.getPath('appData'), 'dev.grimoria.studio');
const userData = smoke ? smoke.result + '-profile' : appConfig;
const configuration = path.join(smoke ? path.dirname(smoke.result) : appConfig, 'server-url');
mkdirSync(userData, { recursive: true, mode: 0o700 });
app.setPath('userData', userData);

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

async function saveServer(server) {
  const directory = await fs.mkdtemp(path.join(path.dirname(configuration), '.server-url-'));
  const temporary = path.join(directory, 'server-url');
  try {
    await fs.writeFile(temporary, server.href, { mode: 0o600 });
    await fs.rename(temporary, configuration);
  } finally {
    await fs.rm(directory, { recursive: true, force: true }).catch(error => console.error(error));
  }
}

function openWindow(options) {
  const window = new BrowserWindow(options);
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

function installLauncherHandlers(launcher, connect) {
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
}

async function waitForSmokeClose(result, launcher) {
  // GUI processes on Windows do not consistently receive a piped stdin.
  const closeSignal = result + '.close';
  const deadline = Date.now() + 60000;
  while (Date.now() < deadline) {
    try {
      await fs.access(closeSignal);
      launcher.close();
      return;
    } catch (error) {
      if (error.code !== 'ENOENT') throw error;
      await delay(50);
    }
  }
  throw new Error('Il collaudo non ha richiesto la chiusura del launcher.');
}

async function start() {
  const local = session.fromPartition('grimoria-launcher');
  const request = requestFrom(session.fromPartition('grimoria-validation', { cache: false }));
  // Each validated instance gets normal browser storage keyed by its web origin.
  const web = session.fromPartition('persist:grimoria-web');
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
    webPreferences: { ...SANDBOX, session: local, preload: path.join(__dirname, 'preload.cjs') },
  });
  launcher.webContents.on('will-frame-navigate', event => event.preventDefault());
  launcher.webContents.on('will-redirect', event => event.preventDefault());
  launcher.on('closed', () => {
    // Closing the launcher closes Studio even if the server page requests beforeunload.
    for (const window of BrowserWindow.getAllWindows()) window.destroy();
    app.quit();
  });

  let client;
  let connecting = false;
  installLauncherHandlers(launcher, async address => {
    if (connecting) throw new Error('Verifica del server già in corso.');
    connecting = true;
    try {
      const server = serverAddress(address);
      const release = await verifyServer(server, request);
      const next = openWindow({
        title: `Grimoria Studio · ${server.origin}`,
        width: 1180, height: 800, minWidth: 640, minHeight: 480,
        show: false,
        webPreferences: { ...SANDBOX, session: web },
      });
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
      // A server-side load failure must not replace the previous instance or settings.
      try {
        await saveServer(server);
      } catch (error) {
        next.destroy();
        throw new Error(`Salvataggio dell’indirizzo non riuscito: ${error.message}`);
      }
      if (client && !client.isDestroyed()) client.destroy();
      client = next;
      next.show();
      return release;
    } finally {
      connecting = false;
    }
  });

  await launcher.loadURL(LAUNCHER);
  if (smoke) {
    const source = await fs.readFile(path.join(ROOT, 'smoke', 'launcher.js'), 'utf8');
    const result = await launcher.webContents.executeJavaScript(`(${source})(${JSON.stringify(smoke.options)})`);
    if (client && !client.isDestroyed()) {
      result.beforeUnloadArmed = await client.webContents.executeJavaScript(`
        window.addEventListener('beforeunload', event => event.preventDefault());
        navigator.userActivation.hasBeenActive;
      `, true);
    }
    await fs.writeFile(smoke.result, JSON.stringify(result));
    await waitForSmokeClose(smoke.result, launcher);
  }
}

if (app.requestSingleInstanceLock()) {
  app.on('second-instance', () => BrowserWindow.getAllWindows().at(-1)?.focus());
  app.whenReady().then(start).catch(error => {
    console.error(error);
    app.exit(1);
  });
} else {
  app.quit();
}
