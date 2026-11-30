const path = require('node:path');
const { app, BrowserWindow, screen, session } = require('electron');

const origin = new URL(process.env.GRIMORIA_PROBE_URL);
if (origin.protocol !== 'http:' || origin.hostname !== '127.0.0.1' || !origin.port) {
  throw new Error('Expected a loopback probe URL with an explicit port');
}
app.setPath('userData', process.env.GRIMORIA_PROBE_PROFILE);
if (process.env.GRIMORIA_PROBE_X11 === '1') app.commandLine.appendSwitch('ozone-platform', 'x11');
const mode = process.env.GRIMORIA_PROBE_MODE;
const allowInput = mode === 'virtual' || process.env.GRIMORIA_PROBE_INPUT_PERMISSION === '1';
const automatic = process.env.GRIMORIA_PROBE_AUTOMATIC === '1';
let main;
let overlay;

function guard(window) {
  window.removeMenu();
  window.webContents.on('did-fail-load', (_event, code, reason) => console.error(`WebView load ${code}: ${reason}`));
  window.webContents.on('preload-error', (_event, _file, error) => console.error(error.message));
  window.webContents.on('render-process-gone', (_event, { reason, exitCode }) => console.error(`Renderer ${reason}: ${exitCode}`));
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
  const metadata = {
    shell: 'electron', electron: process.versions.electron, chromium: process.versions.chrome,
    displays: displays.map(({ bounds, scaleFactor }) => ({ width: bounds.width, height: bounds.height, scale: scaleFactor })),
    secondaryDisplayRequested: mode === 'physical' && Boolean(secondary),
  };
  overlay = new BrowserWindow({ width: 640, height: 360, show: mode === 'physical', x: bounds.x, y: bounds.y, webPreferences });
  main = new BrowserWindow({ width: 1000, height: 720, webPreferences: {
    ...webPreferences,
    preload: path.join(__dirname, 'electron-preload.cjs'),
    additionalArguments: [`--grimoria-runtime=${JSON.stringify(metadata)}`],
  } });
  main.on('closed', () => app.quit());
  guard(overlay);
  guard(main);
  await Promise.all([overlay.loadURL(new URL('/overlay.html', origin).href), main.loadURL(origin.href)]);
}).catch((error) => {
  console.error(error);
  app.exit(1);
});
