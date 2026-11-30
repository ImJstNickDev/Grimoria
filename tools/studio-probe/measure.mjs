const sampleRate = 48_000;
const blockSize = 4800;
const markerThreshold = 0.006;
const markers = { program: 440, layer: 660, monitor: 997 };

function analyze(recording, frequencies = markers) {
  const blocks = Math.floor(recording.length / (2 * blockSize));
  const measurements = {};
  for (const [name, hz] of Object.entries(frequencies)) {
    const cosine = Array.from({ length: blockSize }, (_, frame) => Math.cos(2 * Math.PI * hz * frame / sampleRate));
    const sine = Array.from({ length: blockSize }, (_, frame) => Math.sin(2 * Math.PI * hz * frame / sampleRate));
    const amplitudes = [];
    for (let block = 0; block < blocks; block += 1) {
      let real = 0;
      let imaginary = 0;
      for (let frame = 0; frame < blockSize; frame += 1) {
        const sample = recording.readInt16LE(2 * (block * blockSize + frame)) / 32768;
        real += sample * cosine[frame];
        imaginary += sample * sine[frame];
      }
      amplitudes.push(2 * Math.hypot(real, imaginary) / blockSize);
    }
    const first = amplitudes.findIndex((value) => value >= markerThreshold);
    const last = amplitudes.findLastIndex((value) => value >= markerThreshold);
    measurements[name] = {
      peak: Number(Math.max(0, ...amplitudes).toFixed(5)),
      onsetMs: first === -1 ? null : first * 100,
      blocksDetected: amplitudes.filter((value) => value >= markerThreshold).length,
      gaps: first === -1 ? null : amplitudes.slice(first, last + 1).filter((value) => value < markerThreshold).length,
    };
  }
  return { sampledMs: blocks * 100, markers: measurements };
}

export function measureRoutes(programBytes, monitorBytes) {
  const program = analyze(programBytes);
  const monitor = analyze(monitorBytes);
  let status = 'unconfirmed';
  if (!program.sampledMs || !monitor.sampledMs) status = 'missing';
  else if (program.markers.monitor.blocksDetected || monitor.markers.program.blocksDetected || monitor.markers.layer.blocksDetected) status = 'bleed';
  else if (program.markers.program.blocksDetected >= 3 && program.markers.layer.blocksDetected >= 3 &&
    monitor.markers.monitor.blocksDetected >= 3) status = 'isolated';
  return { status, program, monitor, sampleRate, markerThreshold, resolutionMs: 100 };
}

export function measureObs(recording) {
  return analyze(recording, { media: 300 });
}
