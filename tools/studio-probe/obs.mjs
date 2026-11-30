import { spawn } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { mkdir, writeFile } from 'node:fs/promises';
import { createServer } from 'node:net';
import path from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import OBSWebSocket, { EventSubscription } from 'obs-websocket-js';

async function timeout(promise, message, ms = 5000) {
  const abort = new AbortController();
  try {
    return await Promise.race([promise, sleep(ms, null, { signal: abort.signal }).then(() => { throw new Error(message); })]);
  } finally {
    abort.abort();
  }
}

export async function connectObs(port, password) {
  const client = new OBSWebSocket();
  try {
    await timeout(client.connect(`ws://127.0.0.1:${port}`, password, {
      rpcVersion: 1,
      eventSubscriptions: EventSubscription.Scenes | EventSubscription.Transitions,
    }), 'Timeout OBS WebSocket', 1500);
    const request = (name, data) => timeout(client.call(name, data), `Timeout ${name}`);
    const { obsVersion, obsWebSocketVersion, rpcVersion, platform } = await request('GetVersion');
    return { client, request, report: { status: 'connected', obsVersion, obsWebSocketVersion, rpcVersion, platform } };
  } catch (error) {
    await client.disconnect();
    throw error;
  }
}

export async function observeObs(port, password, inputName) {
  let connection;
  try {
    connection = await connectObs(port, password);
    const report = connection.report;
    await connection.request('GetCurrentProgramScene');
    report.programReadable = true;
    if (inputName) {
      const { monitorType } = await connection.request('GetInputAudioMonitorType', { inputName });
      report.monitorType = monitorType;
    }
    return report;
  } catch (error) {
    return { ...connection?.report, status: 'unavailable', reason: error.message };
  } finally {
    await connection?.client.disconnect();
  }
}

export async function launchFixture(directory, overlayUrl, mediaPath, rememberChild) {
  const port = await new Promise((resolve, reject) => {
    const probe = createServer().on('error', reject).listen(0, '127.0.0.1', () => {
      const selected = probe.address().port;
      probe.close(() => resolve(selected));
    });
  });
  const password = randomBytes(24).toString('base64url');
  const configRoot = path.join(directory, 'obs-studio');
  const plugin = path.join(configRoot, 'plugin_config', 'obs-websocket');
  const profile = path.join(configRoot, 'basic', 'profiles', 'StudioProbe');
  await Promise.all([mkdir(plugin, { recursive: true }), mkdir(profile, { recursive: true })]);
  await Promise.all([
    writeFile(path.join(plugin, 'config.json'), JSON.stringify({
      first_load: true, server_enabled: true, server_port: port, alerts_enabled: false,
      auth_required: true, server_password: password,
    }), { mode: 0o600 }),
    writeFile(path.join(configRoot, 'user.ini'), '[General]\nFirstRun=true\n[Basic]\nProfile=StudioProbe\nProfileDir=StudioProbe\n'),
    writeFile(path.join(profile, 'basic.ini'), '[General]\nName=StudioProbe\n[Audio]\nMonitoringDeviceName=Grimoria OBS\nMonitoringDeviceId=grimoria_obs\n'),
  ]);
  const child = spawn('obs', ['--multi', '--only-bundled-plugins', '--profile', 'StudioProbe',
    '--disable-missing-files-check'], {
    env: { ...process.env, XDG_CONFIG_HOME: directory, QT_QPA_PLATFORM: 'xcb' },
    stdio: ['ignore', 'inherit', 'inherit'],
  });
  rememberChild(child);
  let connection;
  let lastError;
  for (let attempt = 0; attempt < 18 && child.exitCode === null; attempt += 1) {
    try { connection = await connectObs(port, password); break; } catch (error) { lastError = error; }
    await sleep(600);
  }
  if (!connection) return { status: 'unavailable', reason: `Fixture OBS: ${lastError?.message ?? 'processo terminato'}` };
  const { client, request, report } = connection;
  try {
    const initial = await request('GetSceneList');
    report.programReadable = typeof initial.currentProgramSceneName === 'string';
    await request('SetStudioModeEnabled', { studioModeEnabled: true });
    const target = 'Grimoria Studio Probe';
    await request('CreateScene', { sceneName: target });
    try {
      await request('CreateInput', { sceneName: target, inputName: 'Overlay sintetico', inputKind: 'browser_source',
        inputSettings: { is_local_file: false, url: overlayUrl, width: 640, height: 360 }, sceneItemEnabled: true });
      report.browserSource = true;
    } catch (error) {
      report.browserSource = false;
      report.browserSourceError = error.message;
    }
    try {
      await request('CreateInput', { sceneName: target, inputName: 'Tono sintetico', inputKind: 'ffmpeg_source',
        inputSettings: { is_local_file: true, local_file: mediaPath, looping: true, restart_on_activate: true }, sceneItemEnabled: true });
      await request('SetInputAudioMonitorType', { inputName: 'Tono sintetico', monitorType: 'OBS_MONITORING_TYPE_MONITOR_ONLY' });
      report.monitorTypeRequested = 'OBS_MONITORING_TYPE_MONITOR_ONLY';
      report.monitorType = (await request('GetInputAudioMonitorType', { inputName: 'Tono sintetico' })).monitorType;
    } catch (error) {
      report.monitorError = error.message;
    }
    await request('SetCurrentPreviewScene', { sceneName: target });
    const previewDeadline = Date.now() + 3000;
    while (true) {
      const scene = await request('GetCurrentPreviewScene');
      if ((scene.sceneName ?? scene.currentPreviewSceneName) === target) break;
      if (Date.now() >= previewDeadline) throw new Error('OBS non ha applicato la scena di prova in Preview');
      await sleep(100);
    }
    let eventTimestamp;
    client.on('CurrentProgramSceneChanged', (event) => {
      if (event.sceneName === target) eventTimestamp = Date.now();
    });
    const started = Date.now();
    await request('TriggerStudioModeTransition');
    const deadline = started + 3500;
    while (eventTimestamp === undefined && Date.now() < deadline) await sleep(50);
    const current = await request('GetSceneList');
    report.transition = {
      rpcAcknowledged: true,
      programChanged: initial.currentProgramSceneName !== target && current.currentProgramSceneName === target,
      sceneEvent: eventTimestamp !== undefined,
      sceneEventMs: eventTimestamp === undefined ? null : eventTimestamp - started,
    };
    return report;
  } catch (error) {
    return { ...report, status: 'partial', reason: error.message };
  } finally {
    await client.disconnect();
  }
}
