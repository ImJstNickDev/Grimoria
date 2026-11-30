export function classifyDiscontinuities({ discontinuities, discontinuityFrames }, start, end) {
  const counts = { beforeSignal: 0, duringSignal: 0, afterSignal: 0 };
  for (const { expected, actual } of discontinuityFrames) {
    if (Math.max(expected, actual) <= start) counts.beforeSignal += 1;
    else if (Math.min(expected, actual) >= end) counts.afterSignal += 1;
    else counts.duringSignal += 1;
  }
  return { ...counts, signalContinuous: counts.duringSignal === 0 && discontinuityFrames.length === discontinuities };
}
