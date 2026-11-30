import { classifyDiscontinuities } from './continuity.mjs';

const $ = (id) => document.getElementById(id);
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
function within(promise, message, ms = 5000) {
  let timeout;
  return Promise.race([promise, new Promise((_, reject) => {
    timeout = setTimeout(() => reject(new Error(message)), ms);
  })]).finally(() => clearTimeout(timeout));
}

function post(path, value) {
  return fetch(`/api/${path}`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(value),
  });
}

function collectObservations() {
  const form = $('observations');
  for (const select of form.querySelectorAll('select')) {
    select.add(new Option('Non verificato', 'unverified'));
    select.add(new Option('Confermato', 'confirmed'));
    select.add(new Option('Problema', 'problem'));
  }
  form.hidden = false;
  $('status').textContent = 'Indica quello che hai osservato e salva il rapporto.';
  return new Promise((resolve) => {
    form.addEventListener('submit', (event) => {
      event.preventDefault();
      form.hidden = true;
      resolve(Object.fromEntries(new FormData(form)));
    }, { once: true });
  });
}

function trace(event) { void post('trace', { event }).catch(() => {}); }

function webgl() {
  return ['webgl', 'webgl2'].map((api) => {
    const canvas = document.createElement('canvas');
    const gl = canvas.getContext(api);
    if (!gl) return { api, available: false };
    gl.clearColor(0, 0.5, 1, 1);
    gl.clear(gl.COLOR_BUFFER_BIT);
    const pixel = new Uint8Array(4);
    gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixel);
    const debug = gl.getExtension('WEBGL_debug_renderer_info');
    return { api, available: true, pixel: Array.from(pixel), renderer: debug ? gl.getParameter(debug.UNMASKED_RENDERER_WEBGL) : null };
  });
}

async function videoPlayback(path, mime) {
  const video = document.createElement('video');
  video.muted = true;
  video.playsInline = true;
  video.loop = true;
  video.setAttribute('aria-label', mime);
  const supportHint = video.canPlayType(mime);
  let frameCallbacks = 0;
  let callback;
  const onFrame = () => {
    frameCallbacks += 1;
    callback = video.requestVideoFrameCallback(onFrame);
  };
  if (video.requestVideoFrameCallback) callback = video.requestVideoFrameCallback(onFrame);
  $('preview').append(video);
  video.src = path;
  try {
    await within(video.play(), 'Timeout di avvio video');
    trace(`video avviato ${path}`);
    await sleep(1200);
    const quality = video.getVideoPlaybackQuality?.();
    return { mime, supportHint, time: video.currentTime, width: video.videoWidth, height: video.videoHeight,
      frameCallbacks, frames: quality?.totalVideoFrames ?? null, dropped: quality?.droppedVideoFrames ?? null,
      // Some engines provide a post-decode audio byte counter even for a muted video.
      audioDecodedBytes: video.webkitAudioDecodedByteCount ?? null };
  } catch (error) {
    return { mime, supportHint, error: error.message };
  } finally {
    trace(`video completato ${path}`);
    video.pause();
    if (callback != null) video.cancelVideoFrameCallback?.(callback);
  }
}

function addTone(context, destination, hz, start, duration, level, fadeIn) {
  const oscillator = context.createOscillator();
  oscillator.frequency.value = hz;
  const gain = context.createGain();
  gain.gain.setValueAtTime(0, start);
  gain.gain.linearRampToValueAtTime(level, start + fadeIn);
  gain.gain.setValueAtTime(level, start + duration - 0.15);
  gain.gain.linearRampToValueAtTime(0, start + duration);
  oscillator.connect(gain).connect(destination);
  oscillator.start(start);
  oscillator.stop(start + duration);
}

function graph(context, destination) {
  const input = context.createGain();
  const worklet = new AudioWorkletNode(context, 'probe-meter', { outputChannelCount: [1] });
  const metrics = {};
  worklet.port.onmessage = ({ data }) => Object.assign(metrics, data);
  input.connect(worklet).connect(destination);
  return { input, metrics };
}

function reportBus(bus, context, start) {
  const firstFrame = bus.metrics.firstSignalFrame ?? null;
  const scheduledFrame = Math.round(start * context.sampleRate);
  const endFrame = Math.round((start + 2.5) * context.sampleRate);
  const continuity = bus.metrics.discontinuityFrames && classifyDiscontinuities(bus.metrics, scheduledFrame, endFrame);
  return { ...bus.metrics, sampleRate: context.sampleRate, scheduledFrame, endFrame, continuity,
    firstSignalOffsetMs: firstFrame === null ? null : (firstFrame - scheduledFrame) * 1000 / context.sampleRate,
    baseLatencyMs: context.baseLatency == null ? null : 1000 * context.baseLatency,
    outputLatencyMs: context.outputLatency == null ? null : 1000 * context.outputLatency };
}

async function probeAudio(mode, selected) {
  const contexts = [];
  const players = [];
  function context() {
    const audio = new AudioContext();
    contexts.push(audio);
    return audio;
  }
  const programContext = context();
  const capabilities = {
    secureContext: isSecureContext,
    audioWorklet: Boolean(programContext.audioWorklet),
    elementSetSinkId: typeof HTMLMediaElement.prototype.setSinkId === 'function',
    contextSetSinkId: typeof programContext.setSinkId === 'function',
    selectAudioOutput: typeof navigator.mediaDevices?.selectAudioOutput === 'function',
  };
  const result = { capabilities, mode, route: 'silent' };
  try {
    const programResume = programContext.resume();
    programResume.catch(() => {});
    if (!capabilities.audioWorklet) throw new Error('AudioWorklet non disponibile');
    await within(programContext.audioWorklet.addModule('/worklet.js'), 'Timeout di caricamento AudioWorklet');
    trace('worklet caricato');
    let monitorContext = programContext;
    let programOutput = programContext.destination;
    let monitorOutput = programContext.destination;
    const validSelection = selected.program && selected.monitor && selected.program !== selected.monitor;
    if (validSelection && capabilities.elementSetSinkId) {
      result.route = 'media-element';
      [programOutput, monitorOutput] = await Promise.all([selected.program, selected.monitor].map(async (sink) => {
        const output = programContext.createMediaStreamDestination();
        const player = new Audio();
        players.push(player);
        await within(player.setSinkId(sink), 'Timeout durante la selezione del sink');
        player.srcObject = output.stream;
        await within(player.play(), 'Timeout durante l’attivazione del sink');
        return output;
      }));
    } else if (validSelection && capabilities.contextSetSinkId) {
      result.route = 'audio-context';
      monitorContext = context();
      monitorOutput = monitorContext.destination;
      await within(Promise.all([programContext.setSinkId(selected.program), monitorContext.setSinkId(selected.monitor),
        monitorContext.audioWorklet.addModule('/worklet.js'), monitorContext.resume()]), 'Timeout durante la preparazione dei sink');
    } else if (mode === 'virtual') {
      result.route = 'virtual-default';
    } else {
      const silent = programContext.createGain();
      silent.gain.value = 0;
      silent.connect(programContext.destination);
      programOutput = monitorOutput = silent;
    }
    await within(programResume, 'AudioContext in attesa di interazione');
    trace('audio attivo');
    const program = graph(programContext, programOutput);
    const monitor = graph(monitorContext, monitorOutput);
    const programStart = programContext.currentTime + 0.35;
    const monitorStart = monitorContext === programContext ? programStart : monitorContext.currentTime + 0.35;
    result.sharedClock = monitorContext === programContext;
    addTone(programContext, program.input, 440, programStart, 2.5, 0.09, 0.02);
    addTone(programContext, program.input, 660, programStart + 0.5, 2, 0.045, 0.5);
    addTone(monitorContext, monitor.input, 997, monitorStart, 2.5, 0.05, 0.02);
    await sleep(3300);
    result.program = reportBus(program, programContext, programStart);
    result.monitor = reportBus(monitor, monitorContext, monitorStart);
    trace('misura worklet terminata');
  } catch (error) {
    result.error = `${error.name}: ${error.message}`;
  } finally {
    for (const player of players) {
      player.pause();
      player.srcObject = null;
    }
    await within(Promise.allSettled(contexts.map((audio) => audio.close())), 'Timeout di chiusura audio', 2000).catch(() => {});
    trace('audio chiuso');
  }
  return result;
}

async function listOutputs(allowInput) {
  let inputError = null;
  if (allowInput && navigator.mediaDevices?.getUserMedia) {
    try {
      // Obtain output metadata after explicit permission. No input samples are retained or read.
      const permission = navigator.mediaDevices.getUserMedia({ audio: true }).then((stream) => {
        stream.getTracks().forEach((track) => track.stop());
      });
      await within(permission, 'Timeout del dispositivo di ingresso');
    } catch (error) {
      inputError = `${error.name}: ${error.message}`;
    }
  }
  try {
    const devices = await within(navigator.mediaDevices?.enumerateDevices() ?? [], 'Timeout dell’elenco delle uscite', 2500);
    return { outputs: devices.filter(({ kind }) => kind === 'audiooutput'), error: inputError };
  } catch (error) {
    return { outputs: [], error: `${error.name}: ${error.message}` };
  }
}

function populate(outputs) {
  for (const id of ['program', 'monitor']) {
    const select = $(id);
    select.replaceChildren(new Option('Seleziona un’uscita', ''));
    for (const device of outputs) {
      if (!device.deviceId || ['default', 'communications'].includes(device.deviceId)) continue;
      select.add(new Option(device.label || `Uscita ${select.length}`, device.deviceId));
    }
  }
}

const config = await fetch('/api/config').then((response) => response.json());
$('mode').textContent = config.mode === 'physical'
  ? 'Seleziona due uscite distinte. La prova emette toni sintetici su Program e Monitor.'
  : 'Fixture sintetica con audio, video e overlay.';
$('outputs').hidden = config.mode !== 'physical';
let devices = { outputs: [] };
if (config.mode === 'physical') {
  devices = await listOutputs(false);
  populate(devices.outputs);
}
$('devices').addEventListener('click', async () => {
  if (navigator.mediaDevices?.selectAudioOutput) {
    try { await navigator.mediaDevices.selectAudioOutput(); } catch { /* Enumeration can still succeed. */ }
  }
  devices = await listOutputs(false);
  populate(devices.outputs);
});
$('inputPermission').hidden = !config.inputPermission;
$('inputPermission').addEventListener('click', async () => {
  devices = await listOutputs(true);
  populate(devices.outputs);
  $('status').textContent = devices.error ?? 'Elenco uscite aggiornato';
});
$('run').addEventListener('click', async () => {
  $('run').disabled = true;
  $('status').textContent = 'Prova in corso…';
  try {
    if (config.mode !== 'physical') devices = await listOutputs(config.virtualInput);
    const selected = { program: $('program').value, monitor: $('monitor').value };
    if (config.mode === 'virtual') {
      const explicit = devices.outputs.filter(({ deviceId }) => deviceId && !['default', 'communications'].includes(deviceId));
      selected.program = explicit.find(({ label }) => /grimoria[_ ]program/i.test(label))?.deviceId;
      selected.monitor = explicit.find(({ label }) => /grimoria[_ ]monitor/i.test(label))?.deviceId;
    }
    const report = {
      runtime: globalThis.studioProbeRuntime ?? { shell: 'browser' },
      userAgent: navigator.userAgent,
      devices: { count: devices.outputs.length, labelled: devices.outputs.filter(({ label }) => label).length,
        distinctNonDefault: new Set(devices.outputs.map(({ deviceId }) => deviceId).filter((id) => id && !['default', 'communications'].includes(id))).size,
        error: devices.error ?? null,
        ...(config.mode === 'virtual' ? { syntheticLabels: devices.outputs.map(({ label }) => label) } : {}) },
      webgl: webgl(),
    };
    const audio = probeAudio(config.mode, selected);
    const codecs = Promise.all([
      videoPlayback('/probe.mp4', 'video/mp4; codecs="avc1.42E01E, mp4a.40.2"'),
      videoPlayback('/probe.webm', 'video/webm; codecs="vp8, opus"'),
    ]);
    await post('take', {});
    trace('revisione trasmessa');
    [report.audio, report.codecs] = await Promise.all([audio, codecs]);
    trace('misure acquisite');
    $('result').textContent = JSON.stringify(report, null, 2);
    if (config.mode === 'physical') report.operatorObservations = await collectObservations();
    await post('report', report);
    $('status').textContent = 'Prova terminata. Il rapporto JSON è stato salvato dal processo locale.';
  } catch (error) {
    $('status').textContent = error.message;
    await post('report', { error: error.message });
  }
});
$('status').textContent = 'Pronto';
$('run').disabled = false;
$('run').focus();
const button = $('run').getBoundingClientRect();
await post('ready', { x: Math.round(button.x + button.width / 2), y: Math.round(button.y + button.height / 2) });
if (config.automatic) $('run').click();
