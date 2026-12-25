// AudioWorkletProcessor with lock-free stereo ring buffer and silent underrun handling (WO-011).

class GenEmuAudioProcessor extends AudioWorkletProcessor {
  constructor() {
    super();
    // Power-of-2 interleaved stereo sample capacity (~0.37s at 44.1 kHz)
    this.capacity = 32768;
    this.mask = this.capacity - 1;
    this.ring = new Float32Array(this.capacity);
    this.readIdx = 0;
    this.writeIdx = 0;

    this.port.onmessage = (event) => {
      const data = event.data;
      if (data && data.type === 'clear') {
        this.readIdx = 0;
        this.writeIdx = 0;
        return;
      }
      if (!(data instanceof Int16Array)) return;

      const scale = 1.0 / 32768.0;
      const len = data.length;
      for (let i = 0; i < len; i++) {
        const nextWrite = (this.writeIdx + 1) & this.mask;
        if (nextWrite === this.readIdx) {
          // Drop oldest stereo pair on overflow to bound audio latency
          this.readIdx = (this.readIdx + 2) & this.mask;
        }
        this.ring[this.writeIdx] = data[i] * scale;
        this.writeIdx = nextWrite;
      }
    };
  }

  process(_inputs, outputs) {
    const output = outputs[0];
    if (!output || output.length === 0) return true;

    const left = output[0];
    const right = output.length > 1 ? output[1] : null;
    const frames = left.length;

    for (let i = 0; i < frames; i++) {
      const avail = (this.writeIdx - this.readIdx) & this.mask;
      if (avail >= 2) {
        const l = this.ring[this.readIdx];
        this.readIdx = (this.readIdx + 1) & this.mask;
        const r = this.ring[this.readIdx];
        this.readIdx = (this.readIdx + 1) & this.mask;
        left[i] = l;
        if (right) right[i] = r;
      } else {
        // Silent underrun: zero-fill cleanly with no pops or NaNs
        left[i] = 0.0;
        if (right) right[i] = 0.0;
      }
    }
    return true;
  }
}

registerProcessor('genemu-audio-processor', GenEmuAudioProcessor);
