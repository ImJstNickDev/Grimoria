const { app, BrowserWindow, screen, session } = require('electron');

const origin = new URL(process.env.GRIMORIA_PROBE_URL);
if (origin.protocol !== 'http:' || origin.hostname !== '127.0.0.1' || !origin.port) {
  throw new Error('Expected a loopback probe URL with an explicit port');
}
app.setPath('userData', process.env.GRIMORIA_PROBE_PROFILE);
const mode = process.env.GRIMORIA_PROBE_MODE;
const allowInput = mode === 'virtual' || process.env.GRIMORIA_PROBE_INPUT_PERMISSION === '1';
const automatic = process.env.GRIMORIA_PROBE_AUTOMATIC === '1';
let main;
let overlay;

function guard(window) {
  window.webContents.setWindowOpenHandler(() => ({ action: 'deny' }));
  window.webContents.on('will-navigate', (event, url) => {
    if (new URL(url).origin !== origin.origin) event.preventDefault();
  });
}

app.whenReady().then(async () => {
  const desktop = session.defaultSession;
  const ownOrigin = (value) => {
    try { return new URL(value).origin === origin.origin; } catch { return false; }
  };
  desktop.setPermissionCheckHandler((_content, permission, requestingOrigin, details) =>
    ownOrigin(requestingOrigin) && (permission === 'speaker-selection' ||
      (allowInput && permission === 'media' && details.mediaType === 'audio')));
  desktop.setPermissionRequestHandler((_content, permission, callback, details) => {
    callback(ownOrigin(details.requestingUrl) && (permission === 'speaker-selection' ||
      (allowInput && permission === 'media' && details.mediaTypes?.every((type) => type === 'audio'))));
  });
  const primary = screen.getPrimaryDisplay();
  const displays = screen.getAllDisplays();
  const secondary = displays.find(({ id }) => id !== primary.id);
  const bounds = (secondary ?? primary).workArea;
  const webPreferences = {
    backgroundThrottling: false,
    autoplayPolicy: automatic ? 'no-user-gesture-required' : 'user-gesture-required',
  };
  overlay = new BrowserWindow({ width: 640, height: 360, show: mode === 'physical', x: bounds.x, y: bounds.y, webPreferences });
  main = new BrowserWindow({ width: 1000, height: 720, webPreferences });
  main.on('closed', () => app.quit());
  guard(overlay);
  guard(main);
  const metadata = {
    shell: 'electron', electron: process.versions.electron, chromium: process.versions.chrome,
    displays: displays.map(({ bounds, scaleFactor }) => ({ width: bounds.width, height: bounds.height, scale: scaleFactor })),
    secondaryDisplayRequested: mode === 'physical' && Boolean(secondary),
  };
  // Insert before document scripts run, including on an unusually fast localhost load.
  await main.webContents.debugger.attach('1.3');
  await main.webContents.debugger.sendCommand('Page.addScriptToEvaluateOnNewDocument', {
    source: `globalThis.studioProbeRuntime = ${JSON.stringify(metadata)};`,
  });
  await Promise.all([overlay.loadURL(new URL('/overlay.html', origin).href), main.loadURL(origin.href)]);
  main.webContents.debugger.detach();
}).catch((error) => {
  console.error(error);
  app.exit(1);
});
