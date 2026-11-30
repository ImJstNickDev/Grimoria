import { execFileSync, spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { measureObs, measureRoutes } from './measure.mjs';
import { launchFixture, observeObs } from './obs.mjs';

const root = path.dirname(fileURLToPath(import.meta.url));
const { values: options } = parseArgs({ options: {
  shell: { type: 'string', default: 'tauri' },
  mode: { type: 'string', default: 'smoke' },
  out: { type: 'string' },
  automatic: { type: 'boolean' },
  'x11-click': { type: 'boolean' },
  'allow-input-enumeration': { type: 'boolean' },
  'obs-port': { type: 'string' },
  'obs-fixture': { type: 'boolean' },
  'obs-input': { type: 'string' },
} });
if (!['tauri', 'electron'].includes(options.shell) || !['smoke', 'physical', 'virtual'].includes(options.mode)) {
  throw new Error('Use --shell tauri|electron and --mode smoke|physical|virtual');
}
const isolated = options.mode === 'virtual';
const nativeClick = process.platform === 'linux' && (isolated || options['x11-click']);
const physical = options.mode === 'physical';
const inputPermission = physical && Boolean(options['allow-input-enumeration']);
if (isolated && (process.platform !== 'linux' || process.env.GRIMORIA_PROBE_ISOLATED !== '1' ||
    !process.env.PULSE_SERVER?.startsWith(`unix:${process.env.XDG_RUNTIME_DIR}/pulse/`))) {
  throw new Error('Run virtual observation through linux-virtual.sh');
}
if ((physical && (options.automatic || options['x11-click'])) || (!isolated && options['obs-fixture']) ||
    (options['obs-fixture'] && options['obs-port'])) {
  throw new Error('Physical playback requires operator interaction. The OBS fixture requires the private Linux test.');
}
const obsPort = options['obs-port'] === undefined ? null : Number(options['obs-port']);
if (obsPort !== null && (!Number.isInteger(obsPort) || obsPort < 1 || obsPort > 65535)) {
  throw new Error('Use a valid local OBS port');
}

const binary = options.shell === 'tauri'
  ? path.join(root, 'tauri', 'target', 'debug', `grimoria-studio-probe${process.platform === 'win32' ? '.exe' : ''}`)
  : (await import('electron')).default;
const output = path.resolve(options.out ?? path.join(root, 'results', `${process.platform}-${options.shell}-${options.mode}.json`));
const directory = await mkdtemp(path.join(os.tmpdir(), 'grimoria-probe-'));
const startedAt = new Date().toISOString();
const children = [];
const rememberChild = (child) => { children.push(child); child.on('error', (error) => console.error(error.message)); };
const overlay = {};
const trace = [];
const reports = Promise.withResolvers();
reports.promise.catch(() => {});
let ready = null;
let revision = 0;
let takeAt = null;
let submit;
const fixture = new Map([
  ['/', ['index.html', 'text/html; charset=utf-8']],
  ['/overlay.html', ['overlay.html', 'text/html; charset=utf-8']],
  ['/probe.css', ['probe.css', 'text/css; charset=utf-8']],
  ['/probe.js', ['probe.js', 'text/javascript; charset=utf-8']],
  ['/overlay.js', ['overlay.js', 'text/javascript; charset=utf-8']],
  ['/worklet.js', ['worklet.js', 'text/javascript; charset=utf-8']],
  ['/continuity.mjs', ['continuity.mjs', 'text/javascript; charset=utf-8']],
  ['/probe.mp4', ['probe.mp4', 'video/mp4']],
  ['/probe.webm', ['probe.webm', 'video/webm']],
]);
for (const asset of fixture.values()) asset.push(await readFile(path.join(root, 'assets', asset[0])));

function json(response, value) {
  response.writeHead(200, { 'Content-Type': 'application/json' });
  response.end(JSON.stringify(value));
}

function assetResponse(request, response, entry) {
  const [, type, bytes] = entry;
  const headers = { 'Content-Type': type, 'Accept-Ranges': 'bytes' };
  const range = /^bytes=(\d+)-(\d*)$/.exec(request.headers.range ?? '');
  if (range) {
    const start = Number(range[1]);
    const end = range[2] ? Math.min(Number(range[2]), bytes.length - 1) : bytes.length - 1;
    if (start > end) {
      response.writeHead(416, { 'Content-Range': `bytes */${bytes.length}` }).end();
      return;
    }
    response.writeHead(206, { ...headers, 'Content-Range': `bytes ${start}-${end}/${bytes.length}`, 'Content-Length': end - start + 1 });
    response.end(request.method === 'HEAD' ? undefined : bytes.subarray(start, end + 1));
    return;
  }
  response.writeHead(200, { ...headers, 'Content-Length': bytes.length });
  response.end(request.method === 'HEAD' ? undefined : bytes);
}

async function handle(request, response) {
  const base = `http://127.0.0.1:${server.address().port}`;
  if (request.headers.host !== new URL(base).host) { response.writeHead(403).end(); return; }
  const { pathname } = new URL(request.url, base);
  response.setHeader('Cache-Control', 'no-store');
  response.setHeader('Content-Security-Policy', "default-src 'self'; media-src 'self' blob:; frame-ancestors 'none'");
  response.setHeader('Permissions-Policy', `camera=(), microphone=${isolated || inputPermission ? '(self)' : '()'}, speaker-selection=(self)`);
  const entry = fixture.get(pathname);
  if (entry && ['GET', 'HEAD'].includes(request.method)) { assetResponse(request, response, entry); return; }
  if (request.method === 'GET' && pathname === '/api/config') {
    json(response, { mode: options.mode, automatic: Boolean(options.automatic), virtualInput: isolated && options.shell === 'electron', inputPermission });
    return;
  }
  if (request.method === 'GET' && pathname === '/api/state') {
    json(response, { revision, label: revision ? 'Caverna · Program in diretta' : 'Caverna · In attesa' });
    return;
  }
  if (request.method !== 'POST' || request.headers.origin !== base) { response.writeHead(404).end(); return; }
  const chunks = [];
  let length = 0;
  for await (const chunk of request) {
    length += chunk.length;
    if (length > 32_768) { response.writeHead(413).end(); return; }
    chunks.push(chunk);
  }
  const data = JSON.parse(Buffer.concat(chunks).toString());
  switch (pathname) {
    case '/api/ready':
      if (Number.isSafeInteger(data.x) && Number.isSafeInteger(data.y)) ready = data;
      break;
    case '/api/take': revision += 1; takeAt = Date.now(); break;
    case '/api/overlay':
      if (['shell', 'obs'].includes(data.target) && Number.isInteger(data.revision)) {
        const target = overlay[data.target] ??= { revisions: [], userAgent: String(data.userAgent).slice(0, 512) };
        target.revisions.push(data.revision);
        if (data.revision > 0 && takeAt !== null) target.latestUpdateMs = Date.now() - takeAt;
      }
      break;
    case '/api/trace':
      trace.push(String(data.event).slice(0, 100));
      break;
    case '/api/report':
      submit = data;
      reports.resolve(data);
      break;
    default: response.writeHead(404).end(); return;
  }
  json(response, { ok: true });
}

const server = createServer((request, response) => {
  handle(request, response).catch(() => {
    if (!response.headersSent) response.writeHead(400);
    response.end();
  });
});

function record(source) {
  const chunks = [];
  const child = spawn('parec', ['--raw', '--rate=48000', '--channels=1', '--format=s16le', `--device=${source}.monitor`, '--latency-msec=30'],
    { stdio: ['ignore', 'pipe', 'inherit'] });
  rememberChild(child);
  let size = 0;
  child.stdout.on('data', (chunk) => {
    if (size < 48_000 * 2 * 90) { chunks.push(chunk); size += chunk.length; }
  });
  return () => Buffer.concat(chunks);
}

const smallCommand = (command, args) => {
  try { return execFileSync(command, args, { timeout: 5000, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim(); }
  catch { return null; }
};

const loopback = await new Promise((resolve, reject) => {
  server.once('error', reject).listen(0, '127.0.0.1', () => resolve(`http://127.0.0.1:${server.address().port}`));
});
let failure = null;
let obs = { status: 'not-requested' };
let routing = { status: 'unmeasured' };
let programCapture;
let monitorCapture;
let obsCapture;
try {
  if (isolated) {
    const sinks = smallCommand('pactl', ['list', 'short', 'sinks']);
    const names = new Set(sinks?.split('\n').map((line) => line.split('\t')[1]));
    if (!names.has('grimoria_program') || !names.has('grimoria_monitor') || names.size !== 3 || !names.has('grimoria_obs')) {
      throw new Error('Expected only the three isolated synthetic audio sinks');
    }
    programCapture = record('grimoria_program');
    monitorCapture = record('grimoria_monitor');
    if (options['obs-fixture']) obsCapture = record('grimoria_obs');
  }
  if (options['obs-fixture']) {
    obs = await launchFixture(path.join(directory, 'obs-config'), `${loopback}/overlay.html?source=obs`,
      path.join(root, 'assets', 'probe.mp4'), rememberChild);
  } else if (obsPort !== null) {
    obs = await observeObs(obsPort, process.env.GRIMORIA_OBS_PASSWORD, options['obs-input']);
  }
  const child = spawn(binary, options.shell === 'electron' ? [path.join(root, 'electron.cjs')] : [], {
    env: { ...process.env, GRIMORIA_OBS_PASSWORD: '', GRIMORIA_PROBE_URL: loopback,
      GRIMORIA_PROBE_MODE: options.mode, GRIMORIA_PROBE_INPUT_PERMISSION: inputPermission ? '1' : '0', GRIMORIA_PROBE_PROFILE: path.join(directory, options.shell),
      GRIMORIA_PROBE_AUTOMATIC: options.automatic ? '1' : '0', GRIMORIA_PROBE_X11: nativeClick ? '1' : '0',
      ...(options.automatic && options.shell === 'tauri' && process.platform === 'win32'
        ? { WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--autoplay-policy=no-user-gesture-required' } : {}),
    },
    stdio: ['ignore', 'inherit', 'inherit'],
  });
  rememberChild(child);
  child.on('error', (error) => reports.reject(error));
  child.on('exit', (code, signal) => { if (!submit) reports.reject(new Error(`Finestra chiusa prima del rapporto (${code ?? signal})`)); });
  const timer = AbortSignal.timeout(physical || (!nativeClick && !options.automatic) ? 300_000 : 25_000);
  timer.addEventListener('abort', () => reports.reject(new Error('Timeout del rapporto della fixture')), { once: true });
  if (nativeClick && !options.automatic) {
    await Promise.race([reports.promise, (async () => {
      while (!ready && child.exitCode === null && child.signalCode === null && !timer.aborted) await sleep(100);
    })()]);
    if (ready) {
      const id = smallCommand('xdotool', ['search', '--sync', '--onlyvisible', '--name', '^Grimoria Studio Probe$'])?.split('\n').at(-1);
      if (!id) throw new Error('Finestra X11 della prova non trovata');
      smallCommand('xdotool', ['windowraise', id, 'windowfocus', '--sync', id, 'mousemove', '--window', id, String(ready.x), String(ready.y), 'click', '1']);
    }
  } else if (!options.automatic) {
    console.log(`Avvia la prova nella finestra. Rapporto: ${output}`);
  }
  submit = await reports.promise;
  await sleep(900);
} catch (error) {
  failure = error.message;
} finally {
  if (programCapture && monitorCapture) routing = measureRoutes(programCapture(), monitorCapture());
  if (obsCapture) obs.monitorSignal = measureObs(obsCapture());
  server.closeAllConnections();
  server.close();
  for (const child of children.reverse()) child.kill('SIGTERM');
  await sleep(300);
  for (const child of children) if (child.exitCode === null && child.signalCode === null) child.kill('SIGKILL');
  await rm(directory, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }).catch((error) => {
    console.error(`Cartella temporanea: ${error.code}`);
  });
}

const audio = submit?.audio;
const smoke = Boolean(submit?.runtime?.shell === options.shell && audio?.program?.blocks > 0 && audio?.monitor?.blocks > 0 &&
  audio.program.firstSignalFrame !== null && audio.monitor.firstSignalFrame !== null &&
  audio.program.continuity?.signalContinuous && audio.monitor.continuity?.signalContinuous &&
  submit.codecs?.some(({ time, width, height, frames, frameCallbacks }) => time >= 0.5 && width > 0 && height > 0 && Math.max(frames ?? 0, frameCallbacks) >= 5) &&
  overlay.shell?.revisions.includes(1));
const report = {
  format: 1,
  startedAt,
  environment: { platform: process.platform, os: os.release(), arch: process.arch, node: process.version,
    runner: process.env.RUNNER_ENVIRONMENT ?? null, mode: options.mode,
    audioServer: isolated ? smallCommand('pactl', ['info'])?.split('\n').find((line) => line.startsWith('Server Name:'))?.slice(13) ?? null : null,
    automatedAutoplay: Boolean(options.automatic),
  },
  fixture: Object.fromEntries([...fixture.values()].filter(([name]) => name.startsWith('probe.')).map(([name, , bytes]) =>
    [name, createHash('sha256').update(bytes).digest('hex')])),
  runtime: options.shell,
  smoke,
  error: failure ?? submit?.error ?? null,
  playback: submit ?? null,
  ...(smoke ? {} : { trace }),
  overlay,
  routeMeasurement: routing,
  obs,
};
await mkdir(path.dirname(output), { recursive: true });
await writeFile(output, `${JSON.stringify(report, null, 2)}\n`);
console.log(`Grimoria Studio Probe: ${options.shell}, ${options.mode}, fixture ${smoke ? 'OK' : 'incompleta'}, routing ${routing.status}, OBS ${obs.status}\n${output}`);
if (!smoke) process.exitCode = 1;
