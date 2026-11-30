class ProbeMeter extends AudioWorkletProcessor {
  previousFrame = null;
  firstSignalFrame = null;
  discontinuities = 0;
  discontinuityFrames = [];
  blocks = 0;
  peak = 0;

  process(inputs, outputs) {
    const input = inputs[0][0];
    const output = outputs[0][0];
    if (!output) return true;
    if (this.previousFrame !== null && this.previousFrame !== currentFrame) {
      this.discontinuities += 1;
      if (this.discontinuityFrames.length < 16) this.discontinuityFrames.push({ expected: this.previousFrame, actual: currentFrame });
    }
    this.previousFrame = currentFrame + output.length;
    for (let index = 0; index < output.length; index += 1) {
      const sample = input?.[index] ?? 0;
      output[index] = sample;
      this.peak = Math.max(this.peak, Math.abs(sample));
      if (this.firstSignalFrame === null && Math.abs(sample) > 0.002) {
        this.firstSignalFrame = currentFrame + index;
      }
    }
    this.blocks += 1;
    if (this.blocks % 30 === 0) {
      this.port.postMessage({ blocks: this.blocks, firstSignalFrame: this.firstSignalFrame, peak: this.peak, discontinuities: this.discontinuities, discontinuityFrames: this.discontinuityFrames });
    }
    return true;
  }
}

registerProcessor('probe-meter', ProbeMeter);
