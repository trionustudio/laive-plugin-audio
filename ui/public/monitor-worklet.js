// AudioWorkletProcessor para retorno de fone em baixa latência via `/ws/monitor`.
// Mantém um ring buffer estéreo com rampa suave em underrun para evitar cliques.

class LaiveMonitorProcessor extends AudioWorkletProcessor {
  constructor() {
    super();
    this.capacity = 48000; // ~1 s @ 48 kHz
    this.ringL = new Float32Array(this.capacity);
    this.ringR = new Float32Array(this.capacity);
    this.writeIdx = 0;
    this.readIdx = 0;
    this.primed = false;
    this.targetFrames = Math.round(sampleRate * 0.035); // ~35 ms
    this.maxFrames = Math.round(sampleRate * 0.14); // ~140 ms (descarta excesso p/ não acumular atraso)
    this.fade = 0;
    this.reportTick = 0;

    this.port.onmessage = (event) => {
      const msg = event.data;
      if (!msg || !msg.left || !msg.right) return;
      const left = msg.left;
      const right = msg.right;
      const len = left.length;
      const avail = this.available();
      if (avail + len > this.maxFrames) {
        // Descarta excesso antigo mantendo ~targetFrames para preservar baixa latência.
        const drop = avail + len - this.targetFrames;
        this.readIdx = (this.readIdx + drop) % this.capacity;
      }
      for (let i = 0; i < len; i++) {
        this.ringL[this.writeIdx] = left[i];
        this.ringR[this.writeIdx] = right[i];
        this.writeIdx = (this.writeIdx + 1) % this.capacity;
      }
      if (!this.primed && this.available() >= this.targetFrames) {
        this.primed = true;
      }
    };
  }

  available() {
    return (this.writeIdx - this.readIdx + this.capacity) % this.capacity;
  }

  process(_inputs, outputs) {
    const out = outputs[0];
    if (!out || out.length === 0) return true;
    const outL = out[0];
    const outR = out[1] || out[0];
    const frames = outL.length;

    const avail = this.available();
    if (!this.primed || avail < frames) {
      this.primed = false;
      for (let i = 0; i < frames; i++) {
        this.fade *= 0.92;
        outL[i] = 0;
        outR[i] = 0;
      }
    } else {
      for (let i = 0; i < frames; i++) {
        if (this.fade < 1) this.fade = Math.min(1, this.fade + 0.02);
        outL[i] = this.ringL[this.readIdx] * this.fade;
        outR[i] = this.ringR[this.readIdx] * this.fade;
        this.readIdx = (this.readIdx + 1) % this.capacity;
      }
    }

    this.reportTick++;
    if (this.reportTick >= 30) {
      this.reportTick = 0;
      const bufferMs = Math.round((this.available() / sampleRate) * 1000);
      this.port.postMessage({ bufferMs });
    }
    return true;
  }
}

registerProcessor('laive-monitor-processor', LaiveMonitorProcessor);
