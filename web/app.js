// Browser debug viewer for the windmill core.
// This file is a *dumb* frontend: simulation, sound synthesis, timing and colors all come from
// the Rust core (via wasm). It only draws primitives, plays sample buffers and hosts settings.
(() => {
  'use strict';

  // ---- Packed frame layout: must match `layout` in ffi/src/lib.rs -------------------------
  const LAYOUT_VERSION = 1;
  const F = {
    HEADER: 20, W: 0, H: 1, N: 2, PIVOT: 3, PREV: 4, ANGLE: 5, HALF_TURNS: 6,
    AX: 7, AY: 8, BX: 9, BY: 10, LEFT: 11, RIGHT: 12, ON_LINE: 13, VISITED: 14,
    EVENTS: 15, SWEEPS: 16, TIME: 17, HITS: 18, TRAIL: 19,
  };
  const PT = 6; // x, y, flash, visits, note, side
  const EV = 6; // point, from, time, note, pan, audible
  const SW = 5; // px, py, start, delta, age
  const THEME_COLORS = ['background', 'line', 'lineGlow', 'sweep', 'point', 'pointUnvisited',
    'pivot', 'flash', 'sideLeft', 'sideRight'];

  const DEFAULTS = {
    points: 24, speed: 45, clockwise: true, start: 0, seed: 1,
    sound: true, instrument: 0, volume: 50, maxSounds: 12,
    trail: 1.5, colorSides: false, showCounts: false, showStats: true, panelOpen: true,
  };
  const STORE_KEY = 'windmill-debug-settings-v1';

  const $ = (id) => document.getElementById(id);
  const canvas = $('view');
  const ctx = canvas.getContext('2d');
  const statsEl = $('stats');

  let settings = loadSettings();
  let wasm = null;
  let inst = 0;
  let theme = null;
  let paused = false;
  let resetQueued = false;
  let W = 1, H = 1;
  let fps = 60;
  let statsTick = 0;

  // ---- settings persistence (per-browser convenience only) --------------------------------
  function loadSettings() {
    try {
      const raw = localStorage.getItem(STORE_KEY);
      if (raw) return { ...DEFAULTS, ...JSON.parse(raw) };
    } catch { /* storage unavailable */ }
    return { ...DEFAULTS };
  }
  function saveSettings() {
    try { localStorage.setItem(STORE_KEY, JSON.stringify(settings)); } catch { /* ignore */ }
  }

  // ---- wasm bridge -------------------------------------------------------------------------
  function view(ptr, len) { return new Float32Array(wasm.memory.buffer, ptr, len); }

  function readTheme() {
    const t = view(wasm.wm_theme(inst), wasm.wm_theme_len()).slice();
    const th = {};
    THEME_COLORS.forEach((name, k) => {
      const i = k * 4;
      th[name] = { r: Math.round(t[i] * 255), g: Math.round(t[i + 1] * 255), b: Math.round(t[i + 2] * 255), a: t[i + 3] };
    });
    const s = THEME_COLORS.length * 4;
    th.pointRadius = t[s]; th.pivotRadius = t[s + 1]; th.lineWidth = t[s + 2];
    th.glowWidth = t[s + 3]; th.flashRadius = t[s + 4];
    return th;
  }
  const rgba = (c, alpha = 1) => `rgba(${c.r},${c.g},${c.b},${Math.max(0, Math.min(1, c.a * alpha)).toFixed(4)})`;

  function applyLive() {
    wasm.wm_set_speed(inst, settings.speed * Math.PI / 180);
    wasm.wm_set_clockwise(inst, settings.clockwise ? 1 : 0);
    wasm.wm_set_trail_seconds(inst, settings.trail);
    wasm.wm_set_max_sounds_per_sec(inst, settings.sound ? settings.maxSounds : 0);
    if (master) master.gain.value = (settings.volume / 100) ** 2;
    updateSoundHint();
  }
  function resetSim() {
    wasm.wm_reset(inst, settings.points, settings.seed >>> 0, settings.start);
  }

  // ---- canvas sizing -----------------------------------------------------------------------
  function resize() {
    const dpr = window.devicePixelRatio || 1;
    W = Math.max(1, window.innerWidth);
    H = Math.max(1, window.innerHeight);
    canvas.width = Math.round(W * dpr);
    canvas.height = Math.round(H * dpr);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    if (inst) wasm.wm_resize(inst, W, H);
  }

  // ---- audio -------------------------------------------------------------------------------
  let actx = null;
  let master = null;
  let voices = 0;
  const buffers = new Map();
  const MAX_VOICES = 32;

  function unlockAudio() {
    if (!settings.sound) return;
    if (!actx) {
      const AC = window.AudioContext || window.webkitAudioContext;
      if (!AC) return;
      actx = new AC();
      master = actx.createGain();
      master.gain.value = (settings.volume / 100) ** 2;
      master.connect(actx.destination);
      actx.onstatechange = updateSoundHint;
    }
    if (actx.state === 'suspended') actx.resume();
    updateSoundHint();
  }
  function updateSoundHint() {
    const needs = settings.sound && (!actx || actx.state !== 'running');
    $('soundHint').classList.toggle('hidden', !needs);
  }
  function noteBuffer(instrument, note) {
    const key = `${instrument}:${note}`;
    let buf = buffers.get(key);
    if (!buf) {
      const len = wasm.wm_render_note(inst, instrument, note, actx.sampleRate);
      const samples = view(wasm.wm_audio_ptr(inst), len); // view after render: memory may have grown
      buf = actx.createBuffer(1, len, actx.sampleRate);
      buf.copyToChannel(samples, 0);
      buffers.set(key, buf);
    }
    return buf;
  }
  function playNote(note, pan, when) {
    if (voices >= MAX_VOICES) return;
    const src = actx.createBufferSource();
    src.buffer = noteBuffer(settings.instrument, note);
    const gain = actx.createGain();
    gain.gain.value = 0.55;
    let node = src;
    if (actx.createStereoPanner) {
      const p = actx.createStereoPanner();
      p.pan.value = pan * 0.7;
      src.connect(p);
      node = p;
    }
    node.connect(gain);
    gain.connect(master);
    voices++;
    src.onended = () => { voices--; gain.disconnect(); };
    src.start(when);
  }
  function playEvents(events, dt) {
    if (!settings.sound || !actx || actx.state !== 'running' || events.length === 0) return;
    const now = actx.currentTime;
    // Events happened during the last `dt` seconds; replay them with their relative timing.
    for (const e of events) playNote(e.note, e.pan, now + Math.max(0, 0.03 - (dt - e.time)));
  }

  // ---- rendering ---------------------------------------------------------------------------
  function drawSweeps(f, off, count, trailSeconds) {
    if (count === 0 || trailSeconds <= 0) return;
    const R = Math.hypot(W, H) * 2;
    const maxChunk = Math.PI / 4; // keeps the triangle approximation covering the screen
    const c = theme.sweep;
    ctx.globalCompositeOperation = 'lighter';
    for (let k = 0; k < count; k++) {
      const o = off + k * SW;
      const life = 1 - f[o + 4] / trailSeconds;
      if (life <= 0) continue;
      const px = f[o], py = f[o + 1], start = f[o + 2], delta = f[o + 3];
      ctx.fillStyle = rgba(c, life * life);
      ctx.beginPath();
      const steps = Math.max(1, Math.ceil(Math.abs(delta) / maxChunk));
      for (let s = 0; s < steps; s++) {
        const a0 = start + delta * s / steps, a1 = start + delta * (s + 1) / steps;
        const c0 = Math.cos(a0) * R, s0 = Math.sin(a0) * R, c1 = Math.cos(a1) * R, s1 = Math.sin(a1) * R;
        ctx.moveTo(px, py); ctx.lineTo(px + c0, py + s0); ctx.lineTo(px + c1, py + s1); ctx.closePath();
        ctx.moveTo(px, py); ctx.lineTo(px - c0, py - s0); ctx.lineTo(px - c1, py - s1); ctx.closePath();
      }
      ctx.fill();
    }
    ctx.globalCompositeOperation = 'source-over';
  }

  function draw(f, n, pOff, sweeps, sOff) {
    const m = Math.min(W, H);
    ctx.globalCompositeOperation = 'source-over';
    ctx.fillStyle = rgba(theme.background);
    ctx.fillRect(0, 0, W, H);

    drawSweeps(f, sOff, sweeps, f[F.TRAIL]);

    // the line
    ctx.lineCap = 'round';
    ctx.beginPath();
    ctx.moveTo(f[F.AX], f[F.AY]);
    ctx.lineTo(f[F.BX], f[F.BY]);
    ctx.strokeStyle = rgba(theme.lineGlow);
    ctx.lineWidth = Math.max(3, theme.glowWidth * m);
    ctx.stroke();
    ctx.strokeStyle = rgba(theme.line);
    ctx.lineWidth = Math.max(1, theme.lineWidth * m);
    ctx.stroke();

    const r = Math.max(2, theme.pointRadius * m);
    const fr = theme.flashRadius * m;

    // flash glows (additive)
    ctx.globalCompositeOperation = 'lighter';
    for (let i = 0; i < n; i++) {
      const o = pOff + i * PT, flash = f[o + 2];
      if (flash < 0.02) continue;
      const x = f[o], y = f[o + 1], rad = r + fr * (0.4 + 0.6 * flash);
      const g = ctx.createRadialGradient(x, y, 0, x, y, rad);
      g.addColorStop(0, rgba(theme.flash, flash));
      g.addColorStop(1, rgba(theme.flash, 0));
      ctx.fillStyle = g;
      ctx.beginPath(); ctx.arc(x, y, rad, 0, Math.PI * 2); ctx.fill();
    }
    ctx.globalCompositeOperation = 'source-over';

    // points
    for (let i = 0; i < n; i++) {
      const o = pOff + i * PT;
      let c = f[o + 3] > 0 ? theme.point : theme.pointUnvisited;
      if (settings.colorSides && f[o + 5] !== 0) c = f[o + 5] < 0 ? theme.sideLeft : theme.sideRight;
      ctx.fillStyle = rgba(c);
      ctx.beginPath(); ctx.arc(f[o], f[o + 1], r, 0, Math.PI * 2); ctx.fill();
    }

    // pivot
    const po = pOff + f[F.PIVOT] * PT;
    const pr = Math.max(3, theme.pivotRadius * m);
    ctx.fillStyle = rgba(theme.pivot);
    ctx.beginPath(); ctx.arc(f[po], f[po + 1], pr, 0, Math.PI * 2); ctx.fill();
    ctx.strokeStyle = rgba(theme.pivot, 0.45);
    ctx.lineWidth = 1.5;
    ctx.beginPath(); ctx.arc(f[po], f[po + 1], pr + 4, 0, Math.PI * 2); ctx.stroke();

    if (settings.showCounts) {
      ctx.font = '11px ui-monospace, Consolas, monospace';
      ctx.fillStyle = 'rgba(220, 230, 250, 0.8)';
      for (let i = 0; i < n; i++) {
        const o = pOff + i * PT;
        ctx.fillText(String(f[o + 3]), f[o] + r + 3, f[o + 1] - r - 2);
      }
    }
  }

  function updateStats(f, n, pOff) {
    statsEl.classList.toggle('hidden', !settings.showStats);
    if (!settings.showStats || (statsTick++ % 6) !== 0) return;
    let minV = Infinity, maxV = 0;
    for (let i = 0; i < n; i++) {
      const v = f[pOff + i * PT + 3];
      if (v < minV) minV = v;
      if (v > maxV) maxV = v;
    }
    const onLine = f[F.ON_LINE] ? `  (+${f[F.ON_LINE]} on line)` : '';
    statsEl.textContent = [
      `points          ${n}`,
      `pivot changes   ${f[F.HITS]}`,
      `half-turns      ${f[F.HALF_TURNS]}`,
      `visited         ${f[F.VISITED]} / ${n}`,
      `visits min/max  ${minV} / ${maxV}`,
      `sides           L ${f[F.LEFT]}  R ${f[F.RIGHT]}${onLine}`,
      `${paused ? 'PAUSED' : `${settings.speed}°/s`} · ${fps.toFixed(0)} fps`,
    ].join('\n');
  }

  // Read the frame, draw it, then play its events. Events are copied out first because
  // rendering a note can grow wasm memory, which invalidates the frame view.
  function present(dt) {
    const f = view(wasm.wm_frame(inst), wasm.wm_frame_len(inst));
    const n = f[F.N], ne = f[F.EVENTS], ns = f[F.SWEEPS];
    const pOff = F.HEADER, eOff = pOff + n * PT, sOff = eOff + ne * EV;
    draw(f, n, pOff, ns, sOff);
    updateStats(f, n, pOff);
    const events = [];
    for (let k = 0; k < ne; k++) {
      const o = eOff + k * EV;
      if (f[o + 5] > 0.5) events.push({ time: f[o + 2], note: f[o + 3], pan: f[o + 4] });
    }
    playEvents(events, dt);
  }

  let last = performance.now();
  function tick(now) {
    const dt = Math.min(0.1, Math.max(0, (now - last) / 1000));
    last = now;
    if (dt > 0) fps = fps * 0.95 + (1 / dt) * 0.05;
    if (resetQueued) { resetQueued = false; resetSim(); }
    const stepDt = paused ? 0 : dt;
    wasm.wm_step(inst, stepDt); // dt = 0 while paused clears stale events
    present(stepDt);
    requestAnimationFrame(tick);
  }

  // ---- UI ----------------------------------------------------------------------------------
  let toastTimer = 0;
  function toast(msg) {
    const el = $('toast');
    el.textContent = msg;
    el.classList.add('show');
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => el.classList.remove('show'), 1800);
  }

  function setPaused(p) {
    paused = p;
    $('pause').textContent = paused ? 'Resume' : 'Pause';
  }
  function nextHit() {
    setPaused(true);
    unlockAudio();
    wasm.wm_step_to_next_hit(inst);
    present(0);
  }
  function randomSeed() {
    settings.seed = Math.floor(Math.random() * 0xFFFFFFFF) >>> 0;
    $('seed').value = settings.seed;
    saveSettings();
    resetQueued = true;
  }
  function setPanel(open) {
    settings.panelOpen = open;
    $('panel').classList.toggle('hidden', !open);
    saveSettings();
  }

  function initUi() {
    const ranges = [
      ['points', (v) => v, true],
      ['speed', (v) => `${v}°/s`, false],
      ['volume', (v) => `${v}%`, false],
      ['maxSounds', (v) => v, false],
      ['trail', (v) => (v > 0 ? `${Number(v).toFixed(1)} s` : 'off'), false],
    ];
    for (const [key, fmt, resets] of ranges) {
      const input = $(key), out = $(`${key}Out`);
      input.value = settings[key];
      out.textContent = fmt(settings[key]);
      input.addEventListener('input', () => {
        settings[key] = Number(input.value);
        out.textContent = fmt(settings[key]);
        saveSettings();
        if (resets) resetQueued = true; else applyLive();
      });
    }

    const selects = [['direction', 'clockwise', (v) => v === '1', (v) => (v ? '1' : '0'), false],
      ['start', 'start', Number, String, true],
      ['instrument', 'instrument', Number, String, false]];
    for (const [id, key, parse, show, resets] of selects) {
      const el = $(id);
      el.value = show(settings[key]);
      el.addEventListener('change', () => {
        settings[key] = parse(el.value);
        saveSettings();
        if (resets) resetQueued = true; else applyLive();
      });
    }

    for (const key of ['sound', 'colorSides', 'showCounts', 'showStats']) {
      const el = $(key);
      el.checked = settings[key];
      el.addEventListener('change', () => {
        settings[key] = el.checked;
        saveSettings();
        if (key === 'sound') { if (el.checked) unlockAudio(); applyLive(); }
      });
    }

    const seed = $('seed');
    seed.value = settings.seed;
    seed.addEventListener('change', () => {
      settings.seed = (Number(seed.value) || 0) >>> 0;
      seed.value = settings.seed;
      saveSettings();
      resetQueued = true;
    });
    $('seedRandom').addEventListener('click', randomSeed);
    $('restart').addEventListener('click', () => { resetQueued = true; });
    $('pause').addEventListener('click', () => setPaused(!paused));
    $('next').addEventListener('click', nextHit);
    $('gear').addEventListener('click', () => setPanel($('panel').classList.contains('hidden')));
    setPanel(settings.panelOpen);

    window.addEventListener('pointerdown', unlockAudio);
    canvas.addEventListener('pointerdown', (e) => {
      if (!e.shiftKey) return;
      const r = wasm.wm_add_point(inst, e.clientX, e.clientY);
      const errors = { '-1': 'Outside the area', '-2': 'Too close to another point',
        '-3': 'Nearly collinear with two other points', '-4': 'Point limit reached' };
      toast(r >= 0 ? `Added point #${r}` : errors[r]);
    });

    window.addEventListener('keydown', (e) => {
      unlockAudio();
      if (e.target instanceof HTMLInputElement || e.target instanceof HTMLSelectElement) return;
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      switch (e.key.toLowerCase()) {
        case ' ': setPaused(!paused); e.preventDefault(); break;
        case 'n': nextHit(); break;
        case 'r': randomSeed(); break;
        case 'h': setPanel($('panel').classList.contains('hidden')); break;
        case 'm':
          settings.sound = !settings.sound;
          $('sound').checked = settings.sound;
          saveSettings();
          if (settings.sound) unlockAudio();
          applyLive();
          toast(settings.sound ? 'Sound on' : 'Sound off');
          break;
        default: break;
      }
    });
    window.addEventListener('resize', resize);
  }

  function fail(msg) {
    const el = $('error');
    el.textContent = msg;
    el.style.display = 'grid';
  }

  async function main() {
    if (typeof window.WINDMILL_WASM_BASE64 !== 'string') {
      fail('windmill_wasm.js is missing. Run build_web.ps1 first, then reload.');
      return;
    }
    const bin = atob(window.WINDMILL_WASM_BASE64);
    const bytes = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
    const { instance } = await WebAssembly.instantiate(bytes, {});
    wasm = instance.exports;
    if (wasm.wm_layout_version() !== LAYOUT_VERSION) {
      fail('Frame layout mismatch between app.js and the wasm build. Rebuild with build_web.ps1.');
      return;
    }
    resize();
    inst = wasm.wm_create(W, H, settings.points, settings.seed >>> 0, settings.start);
    theme = readTheme();
    initUi();
    applyLive();
    requestAnimationFrame((t) => { last = t; tick(t); });
  }

  main().catch((err) => fail(`Failed to start: ${err && err.message ? err.message : err}`));
})();
