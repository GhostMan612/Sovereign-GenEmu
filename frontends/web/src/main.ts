import init, { WasmGenEmu, wasm_memory } from './pkg/genemu_wasm.js';
import appIconUrl from '../../../assets/icons/genemu_icon.png';
import dpadSvgUrl from '../../../assets/controls/dpad_8way.svg';
import buttonsSvgUrl from '../../../assets/controls/buttons_abcxyz.svg';
import stateSaveWavUrl from '../../../assets/sfx/state_save.wav';

// Genesis 6-button bitmask (matches manifests/emulator_contract.json)
const BTN_UP = 0x0001;
const BTN_DOWN = 0x0002;
const BTN_LEFT = 0x0004;
const BTN_RIGHT = 0x0008;
const BTN_A = 0x0010;
const BTN_B = 0x0020;
const BTN_C = 0x0040;
const BTN_START = 0x0080;
const BTN_X = 0x0100;
const BTN_Y = 0x0200;
const BTN_Z = 0x0400;
const BTN_MODE = 0x0800;

const DB_NAME = 'sovereign-genemu-db';
const DB_VERSION = 1;
const STORE_SRAM = 'sram';
const STORE_STATES = 'savestates';
const NTSC_FRAME_MS = 1000 / 59.922743;
const PAL_FRAME_MS = 1000 / 50.0;
const CRC_HEX_RE = /^0x[0-9A-Fa-f]{8}$/;

const KEY_BINDINGS: Record<string, number> = {
  ArrowUp: BTN_UP,
  ArrowDown: BTN_DOWN,
  ArrowLeft: BTN_LEFT,
  ArrowRight: BTN_RIGHT,
  KeyZ: BTN_A,
  KeyX: BTN_B,
  KeyC: BTN_C,
  KeyA: BTN_X,
  KeyS: BTN_Y,
  KeyD: BTN_Z,
  Enter: BTN_START,
  ShiftRight: BTN_MODE,
  ShiftLeft: BTN_MODE,
};

function openDb(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(DB_NAME, DB_VERSION);
    req.onupgradeneeded = () => {
      const db = req.result;
      if (!db.objectStoreNames.contains(STORE_SRAM)) db.createObjectStore(STORE_SRAM);
      if (!db.objectStoreNames.contains(STORE_STATES)) db.createObjectStore(STORE_STATES);
    };
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}

async function idbGet(store: string, key: string): Promise<Uint8Array | null> {
  const db = await openDb();
  return new Promise((resolve, reject) => {
    const tx = db.transaction(store, 'readonly');
    const req = tx.objectStore(store).get(key);
    req.onsuccess = () => resolve(req.result instanceof Uint8Array ? req.result : null);
    req.onerror = () => reject(req.error);
  });
}

async function idbPut(store: string, key: string, data: Uint8Array): Promise<void> {
  const db = await openDb();
  return new Promise((resolve, reject) => {
    const tx = db.transaction(store, 'readwrite');
    tx.objectStore(store).put(data, key);
    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(tx.error);
  });
}

function pollGamepadMask(): number {
  const pads = navigator.getGamepads ? navigator.getGamepads() : [];
  const pad = pads.find((p): p is Gamepad => p !== null && p.connected);
  if (!pad) return 0;

  let mask = 0;
  const pressed = (idx: number) => idx < pad.buttons.length && pad.buttons[idx].pressed;
  const ax = pad.axes.length > 0 ? pad.axes[0] : 0;
  const ay = pad.axes.length > 1 ? pad.axes[1] : 0;

  if (pressed(12) || ay < -0.35) mask |= BTN_UP;
  if (pressed(13) || ay > 0.35) mask |= BTN_DOWN;
  if (pressed(14) || ax < -0.35) mask |= BTN_LEFT;
  if (pressed(15) || ax > 0.35) mask |= BTN_RIGHT;

  // Standard Gamepad layout -> Genesis 6-button layout
  if (pressed(2)) mask |= BTN_A;
  if (pressed(0)) mask |= BTN_B;
  if (pressed(1)) mask |= BTN_C;
  if (pressed(3)) mask |= BTN_Y;
  if (pressed(4)) mask |= BTN_X;
  if (pressed(5)) mask |= BTN_Z;
  if (pressed(9)) mask |= BTN_START;
  if (pressed(8)) mask |= BTN_MODE;
  return mask;
}

async function main(): Promise<void> {
  const canvas = document.getElementById('screen') as HTMLCanvasElement;
  const ctx = canvas.getContext('2d', { alpha: false });
  if (!ctx) throw new Error('2D canvas context unavailable');

  // Wire clean-room master assets from manifests/assets_manifest.json
  const favicon = document.createElement('link');
  favicon.rel = 'icon';
  favicon.type = 'image/png';
  favicon.href = appIconUrl;
  document.head.appendChild(favicon);
  (document.getElementById('brand-icon') as HTMLImageElement).src = appIconUrl;
  (document.getElementById('legend-dpad') as HTMLImageElement).src = dpadSvgUrl;
  (document.getElementById('legend-buttons') as HTMLImageElement).src = buttonsSvgUrl;

  const statusEl = document.getElementById('status') as HTMLElement;
  const romInput = document.getElementById('rom-input') as HTMLInputElement;
  const emptyOverlay = document.getElementById('empty-overlay') as HTMLElement;
  const dropStage = document.getElementById('drop-stage') as HTMLElement;
  const scanlinesEl = document.getElementById('scanlines') as HTMLElement;
  const menuPopover = document.getElementById('menu-popover') as HTMLElement;
  const menuToggle = document.getElementById('menu-toggle') as HTMLButtonElement;
  const btnDemo = document.getElementById('btn-demo') as HTMLButtonElement;
  const btnDemoHero = document.getElementById('btn-demo-hero') as HTMLButtonElement;
  const btnSave = document.getElementById('btn-save') as HTMLButtonElement;
  const btnLoad = document.getElementById('btn-load') as HTMLButtonElement;
  const btnCrt = document.getElementById('btn-crt') as HTMLButtonElement;
  const btnReset = document.getElementById('btn-reset') as HTMLButtonElement;

  const wasmOutputs = await init();
  const memory = (wasm_memory() as WebAssembly.Memory) ?? wasmOutputs.memory;

  let audioCtx: AudioContext | null = null;
  let workletNode: AudioWorkletNode | null = null;
  let saveChimeBuffer: AudioBuffer | null = null;
  let emuSampleRate = 44100;
  let emu = new WasmGenEmu(emuSampleRate);
  emu.set_pad_type(0, true);

  let romLoaded = false;
  let romTitle = '';
  let romCrc = 'demo';
  let framePeriodMs = NTSC_FRAME_MS;
  let keyMask = 0;
  let crtEnabled = false;
  let pausedByVisibility = false;

  // Zero-copy typed array views over WASM linear memory, automatically refreshed on memory growth
  let cachedBuffer: ArrayBuffer | null = null;
  let cachedFbPtr = 0;
  let cachedFbLen = 0;
  let cachedAudioPtr = 0;
  let fbView: Uint8ClampedArray<ArrayBuffer> | null = null;
  let audioView: Int16Array<ArrayBuffer> | null = null;

  function invalidateViews(): void {
    cachedBuffer = null;
    fbView = null;
    audioView = null;
  }

  function ensureZeroCopyViews(): {
    fb: Uint8ClampedArray<ArrayBuffer>;
    audio: Int16Array<ArrayBuffer>;
  } {
    const liveBuf = memory.buffer as ArrayBuffer;
    const fbPtr = emu.framebuffer_ptr();
    const fbLen = emu.framebuffer_len();
    const audioPtr = emu.audio_ptr();

    if (
      liveBuf !== cachedBuffer ||
      fbPtr !== cachedFbPtr ||
      fbLen !== cachedFbLen ||
      audioPtr !== cachedAudioPtr ||
      !fbView ||
      !audioView
    ) {
      cachedBuffer = liveBuf;
      cachedFbPtr = fbPtr;
      cachedFbLen = fbLen;
      cachedAudioPtr = audioPtr;
      fbView = new Uint8ClampedArray(liveBuf, fbPtr, fbLen);
      audioView = new Int16Array(liveBuf, audioPtr, 4096);
    }
    return { fb: fbView, audio: audioView };
  }

  async function ensureAudioUnlocked(): Promise<void> {
    if (!audioCtx) {
      audioCtx = new AudioContext({ sampleRate: 44100, latencyHint: 'interactive' });
      const actualRate = Math.round(audioCtx.sampleRate);
      if (!romLoaded && actualRate > 0 && actualRate !== emuSampleRate) {
        emu.free();
        emuSampleRate = actualRate;
        emu = new WasmGenEmu(emuSampleRate);
        emu.set_pad_type(0, true);
        invalidateViews();
      }
      try {
        await audioCtx.audioWorklet.addModule('./audio-worklet.js');
        workletNode = new AudioWorkletNode(audioCtx, 'genemu-audio-processor', {
          numberOfInputs: 0,
          numberOfOutputs: 1,
          outputChannelCount: [2],
        });
        workletNode.connect(audioCtx.destination);
      } catch {
        workletNode = null;
      }
      // Decode local bundled save-state confirmation chime (100% static asset)
      try {
        const resp = await fetch(stateSaveWavUrl);
        if (resp.ok) {
          saveChimeBuffer = await audioCtx.decodeAudioData(await resp.arrayBuffer());
        }
      } catch {
        saveChimeBuffer = null;
      }
    }
    if (audioCtx.state === 'suspended' && !pausedByVisibility) {
      await audioCtx.resume().catch(() => undefined);
    }
  }

  function playSaveChime(): void {
    if (!audioCtx || !saveChimeBuffer || audioCtx.state !== 'running') return;
    const src = audioCtx.createBufferSource();
    src.buffer = saveChimeBuffer;
    src.connect(audioCtx.destination);
    src.start();
  }

  async function flushDirtySram(): Promise<void> {
    if (!romLoaded) return;
    const dirty = emu.take_dirty_sram();
    if (dirty && dirty.length > 0) {
      await idbPut(STORE_SRAM, romCrc, dirty).catch(() => undefined);
    }
  }

  function applyRomSummary(summary: string): void {
    const parts = summary.split('|');
    const rawCrc = (parts[parts.length - 1] ?? '').trim();
    const region = (parts[parts.length - 2] ?? 'NtscU').trim();
    romTitle = (parts[0] || 'Genesis ROM').trim();
    romCrc = CRC_HEX_RE.test(rawCrc) ? rawCrc : 'demo';
    framePeriodMs = region.toLowerCase() === 'pal' ? PAL_FRAME_MS : NTSC_FRAME_MS;
    romLoaded = true;
    emptyOverlay.classList.add('hidden');
    statusEl.textContent = `${romTitle} · ${region} · ${romCrc}`;
  }

  async function loadRomBytes(bytes: Uint8Array | null): Promise<void> {
    await ensureAudioUnlocked();
    await flushDirtySram();
    try {
      const summary = bytes ? emu.load_rom(bytes) : emu.load_demo_rom();
      applyRomSummary(summary);
      invalidateViews();
      const savedSram = await idbGet(STORE_SRAM, romCrc).catch(() => null);
      if (savedSram) emu.load_sram(savedSram);
      workletNode?.port.postMessage({ type: 'clear' });
    } catch (err) {
      statusEl.textContent = `ROM error: ${String(err)}`;
    }
  }

  async function saveState(): Promise<void> {
    if (!romLoaded) return;
    try {
      const bytes = emu.save_state();
      await idbPut(STORE_STATES, romCrc, bytes);
      playSaveChime();
      statusEl.textContent = `${romTitle} · State saved (${bytes.length} B)`;
    } catch (err) {
      statusEl.textContent = `Save failed: ${String(err)}`;
    }
  }

  async function loadState(): Promise<void> {
    if (!romLoaded) return;
    const bytes = await idbGet(STORE_STATES, romCrc).catch(() => null);
    if (!bytes) {
      statusEl.textContent = `${romTitle} · No saved state`;
      return;
    }
    const ok = emu.load_state(bytes);
    statusEl.textContent = ok
      ? `${romTitle} · State loaded`
      : `${romTitle} · Corrupt save state rejected`;
  }

  // UI wiring
  menuToggle.addEventListener('click', () => menuPopover.classList.toggle('open'));
  btnDemo.addEventListener('click', () => void loadRomBytes(null));
  btnDemoHero.addEventListener('click', () => void loadRomBytes(null));
  btnSave.addEventListener('click', () => void saveState());
  btnLoad.addEventListener('click', () => void loadState());
  btnReset.addEventListener('click', () => {
    if (romLoaded) emu.reset(false);
  });
  btnCrt.addEventListener('click', () => {
    crtEnabled = !crtEnabled;
    scanlinesEl.classList.toggle('enabled', crtEnabled);
    btnCrt.textContent = crtEnabled ? 'CRT: ON' : 'CRT: OFF';
  });

  romInput.addEventListener('change', async () => {
    const file = romInput.files?.[0];
    if (!file) return;
    const buf = new Uint8Array(await file.arrayBuffer());
    await loadRomBytes(buf);
    romInput.value = '';
  });

  // Drag-and-drop local ROM loading (zero network uploads)
  dropStage.addEventListener('dragover', (e) => {
    e.preventDefault();
    dropStage.classList.add('drop-active');
  });
  dropStage.addEventListener('dragleave', () => dropStage.classList.remove('drop-active'));
  dropStage.addEventListener('drop', async (e) => {
    e.preventDefault();
    dropStage.classList.remove('drop-active');
    const file = e.dataTransfer?.files?.[0];
    if (!file) return;
    const buf = new Uint8Array(await file.arrayBuffer());
    await loadRomBytes(buf);
  });

  window.addEventListener('keydown', (e) => {
    void ensureAudioUnlocked();
    if (e.code === 'F5') {
      e.preventDefault();
      void saveState();
      return;
    }
    if (e.code === 'F8') {
      e.preventDefault();
      void loadState();
      return;
    }
    const bit = KEY_BINDINGS[e.code];
    if (bit) {
      e.preventDefault();
      keyMask |= bit;
    }
  });

  window.addEventListener('keyup', (e) => {
    const bit = KEY_BINDINGS[e.code];
    if (bit) {
      e.preventDefault();
      keyMask &= ~bit;
    }
  });

  window.addEventListener('blur', () => {
    keyMask = 0;
  });

  // Pause emulation, clear keys, flush SRAM, and mute audio cleanly on tab hide
  document.addEventListener('visibilitychange', () => {
    pausedByVisibility = document.hidden;
    if (document.hidden) {
      keyMask = 0;
      void flushDirtySram();
      workletNode?.port.postMessage({ type: 'clear' });
      if (audioCtx && audioCtx.state === 'running') {
        void audioCtx.suspend().catch(() => undefined);
      }
    } else if (audioCtx && audioCtx.state === 'suspended' && romLoaded) {
      void audioCtx.resume().catch(() => undefined);
    }
  });

  window.addEventListener('beforeunload', () => {
    void flushDirtySram();
  });

  let lastTs = performance.now();
  let accumMs = 0;
  let fpsWindowStart = lastTs;
  let fpsFrames = 0;
  let sramFlushCounter = 0;

  function renderFrameToCanvas(fb: Uint8ClampedArray<ArrayBuffer>, w: number, h: number): void {
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    // genemu-core tightly packs active scanlines at stride `w * 4` (both H40=320 and H32=256).
    const activeBytes = w * h * 4;
    const directSlice = fb.subarray(0, activeBytes);
    const img = new ImageData(directSlice, w, h);
    ctx!.putImageData(img, 0, 0);
  }

  function tick(now: number): void {
    requestAnimationFrame(tick);

    const dt = Math.min(now - lastTs, 100);
    lastTs = now;

    if (!romLoaded || pausedByVisibility) return;

    accumMs = Math.min(accumMs + dt, framePeriodMs * 2);
    let stepped = false;
    let guard = 0;
    while (accumMs >= framePeriodMs && guard < 2) {
      accumMs -= framePeriodMs;
      guard++;

      emu.set_input(0, (keyMask | pollGamepadMask()) & 0x0fff);
      const drained = emu.step_frame();
      const { audio } = ensureZeroCopyViews();

      if (drained > 0 && workletNode) {
        const chunk = audio.slice(0, drained);
        workletNode.port.postMessage(chunk, [chunk.buffer]);
      }

      stepped = true;
      fpsFrames++;
      sramFlushCounter++;
    }

    if (stepped) {
      const { fb } = ensureZeroCopyViews();
      renderFrameToCanvas(fb, emu.active_width(), emu.active_height());
    }

    if (sramFlushCounter >= 180) {
      sramFlushCounter = 0;
      void flushDirtySram();
    }

    const elapsed = now - fpsWindowStart;
    if (elapsed >= 1000) {
      const fps = (fpsFrames * 1000) / elapsed;
      statusEl.textContent = `${romTitle} · ${fps.toFixed(1)} fps · ${romCrc}`;
      fpsFrames = 0;
      fpsWindowStart = now;
    }
  }

  requestAnimationFrame(tick);
}

void main();
