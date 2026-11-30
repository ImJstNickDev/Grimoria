class ProbeMeter extends AudioWorkletProcessor {
  previousFrame = null;
  firstSignalFrame = null;
  discontinuities = 0;
  blocks = 0;
  peak = 0;

  process(inputs, outputs) {
    const input = inputs[0][0];
    const output = outputs[0][0];
    if (!input || !output) return true;
    if (this.previousFrame !== null && this.previousFrame !== currentFrame) this.discontinuities += 1;
    this.previousFrame = currentFrame + input.length;
    for (let index = 0; index < input.length; index += 1) {
      const sample = input[index];
      output[index] = sample;
      this.peak = Math.max(this.peak, Math.abs(sample));
      if (this.firstSignalFrame === null && Math.abs(sample) > 0.002) {
        this.firstSignalFrame = currentFrame + index;
      }
    }
    this.blocks += 1;
    if (this.blocks % 30 === 0) {
      this.port.postMessage({ blocks: this.blocks, firstSignalFrame: this.firstSignalFrame, peak: this.peak, discontinuities: this.discontinuities });
    }
    return true;
  }
}

registerProcessor('probe-meter', ProbeMeter);
