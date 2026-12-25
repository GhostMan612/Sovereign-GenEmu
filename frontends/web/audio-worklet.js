// Sovereign GenEmu AudioWorkletProcessor Ring Buffer (WO-011)
class GenEmuAudioProcessor extends AudioWorkletProcessor {
  constructor() {
    super();
    this.capacity = 16384; // Interleaved stereo i16 frames
    this.ring = new Float32Array(this.capacity);
    this.readIdx = 0;
    this.writeIdx = 0;
    this.port.onmessage = (event) => {
      const pcm = event.data; // Int16Array interleaved [L, R, ...]
      for (let i = 0; i < pcm.length; i++) {
        this.ring[this.writeIdx] = pcm[i] / 32768.0;
        this.writeIdx = (this.writeIdx + 1) % this.capacity;
      }
    };
  }

  process(_inputs, outputs) {
    const out = outputs[0];
    if (!out || out.length < 2) return true;
    const left = out[0];
    const right = out[1];
    for (let i = 0; i < left.length; i++) {
      if (this.readIdx !== this.writeIdx) {
        left[i] = this.ring[this.readIdx];
        this.readIdx = (this.readIdx + 1) % this.capacity;
        right[i] = this.ring[this.readIdx];
        this.readIdx = (this.readIdx + 1) % this.capacity;
      } else {
        left[i] = 0.0;
        right[i] = 0.0;
      }
    }
    return true;
  }
}

registerProcessor("genemu-audio-processor", GenEmuAudioProcessor);
