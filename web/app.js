// Browser debug viewer for the windmill core.
// This file is a *dumb* frontend: simulation, sound synthesis, timing and the visual styles all
// come from the Rust core (via wasm). It implements each style *feature* once (glow passes,
// wedges, chords, ripples or watercolour blooms, stars, grids, scanlines, paper texture,
// symmetry, point shapes) and draws in batches:
// geometry is grouped into a few Path2D buckets per frame, static layers are pre-rendered.
(() => {
  'use strict';

  // ---- packed frame layout v2: must match `layout` in ffi/src/lib.rs ----------------------
  const LAYOUT_VERSION = 2;
  const F = {
    HEADER: 24, N: 2, PIVOT: 3, ANGLE: 5, HALF_TURNS: 6, LEFT: 11, RIGHT: 12, ON_LINE: 13,
    VISITED: 14, EVENTS: 15, SWEEPS: 16, HITS: 18, TRAIL: 19, CHORDS: 20, RIPPLES: 21,
    CHORD_SECONDS: 22, RIPPLE_SECONDS: 23,
  };
  const PT = 6; // x, y, flash, visits, note, side
  const EV = 6; // point, from, time, note, pan, audible
  const SW = 5; // px, py, start, delta, age
  const CH = 5; // x1, y1, x2, y2, age
  const RP = 4; // x, y, age, note
  const HUE = { LINE: 1, GLOW: 2, SWEEP: 4, CHORDS: 8, RIPPLES: 16 }; // style.rs `hue`
  const BLEND = { additive: 'lighter', normal: 'source-over', multiply: 'multiply' };
  const NOTE_MAX = 14;
  const ALPHA_STEPS = 10;
  const HUE_STEPS = 24;
  const TAU = Math.PI * 2;
  const FADE_SECONDS = 0.5;

  // ---- settings ---------------------------------------------------------------------------
  // Slider ranges [min, max, step] live here only; index.html gets them at startup.
  const RANGES = {
    points: [2, 80, 1],
    speed: [1, 90, 0.5],
    volume: [0, 100, 1],
    maxSounds: [1, 20, 1],
    trail: [0, 3, 0.05],
    glow: [0, 1.5, 0.05],
  };
  const DEFAULTS = {
    style: 0, points: 24, speed: 30, clockwise: true, start: 0, seed: 1,
    sound: true, instrument: 0, volume: 60, maxSounds: 8,
    trail: 1.5, glow: 1, colorSides: false, showCounts: false, showStats: true, panelOpen: true,
  };
  const STORE_KEY = 'windmill-debug-settings-v2';

  function loadSettings() {
    let s = { ...DEFAULTS };
    try {
      const raw = localStorage.getItem(STORE_KEY);
      if (raw) s = { ...s, ...JSON.parse(raw) };
    } catch { /* storage unavailable */ }
    for (const [key, [lo, hi]] of Object.entries(RANGES)) {
      const v = Number(s[key]);
      s[key] = Number.isFinite(v) ? Math.min(hi, Math.max(lo, v)) : DEFAULTS[key];
    }
    return s;
  }
  function saveSettings() {
    try { localStorage.setItem(STORE_KEY, JSON.stringify(settings)); } catch { /* ignore */ }
  }

  // ---- state ------------------------------------------------------------------------------
  const $ = (id) => document.getElementById(id);
  const canvas = $('view');
  const ctx = canvas.getContext('2d', { alpha: false });
  const statsEl = $('stats');
  const bgCanvas = document.createElement('canvas');
  const bgCtx = bgCanvas.getContext('2d', { alpha: false });
  const overlayCanvas = document.createElement('canvas');
  const ovCtx = overlayCanvas.getContext('2d');
  const snapCanvas = document.createElement('canvas');
  const snapCtx = snapCanvas.getContext('2d', { alpha: false });
  const flashSprite = document.createElement('canvas');

  let settings = loadSettings();
  let wasm = null;
  let inst = 0;
  let styles = [];
  let style = null;
  let paused = false;
  let resetQueued = false;
  let resizeQueued = false;
  let hasOverlay = false;
  let stars = [];
  let fade = 0;
  let W = 1, H = 1, M = 1, diag = 1, dpr = 1;
  let fps = 60;
  let drawMs = 0;
  let statsTick = 0;

  // ---- colors -----------------------------------------------------------------------------
  const clamp01 = (v) => (v < 0 ? 0 : v > 1 ? 1 : v);
  const css = (c, a = 1) =>
    `rgba(${Math.round(c[0] * 255)},${Math.round(c[1] * 255)},${Math.round(c[2] * 255)},${clamp01(c[3] * a).toFixed(3)})`;
  /** Orientation of a line (period π) mapped to 0..1, continuous. */
  const orient = (angle) => 0.5 - 0.5 * Math.cos(2 * angle);
  const hueOn = (target) => style.hue_range > 0 && (style.hue_targets & target) !== 0;
  function hsla(t, a) {
    const h = (((style.hue_base + style.hue_range * t) % 360) + 360) % 360;
    return `hsla(${h.toFixed(1)},${Math.round(style.saturation * 100)}%,${Math.round(style.lightness * 100)}%,${clamp01(a).toFixed(3)})`;
  }
  const paint = (target, c, t, aMul) => (hueOn(target) ? hsla(t, c[3] * aMul) : css(c, aMul));

  // ---- wasm bridge ------------------------------------------------------------------------
  const view = (ptr, len) => new Float32Array(wasm.memory.buffer, ptr, len);

  function readStyles() {
    const dec = new TextDecoder();
    const out = [];
    const count = wasm.wm_style_count();
    for (let i = 0; i < count; i++) {
      const ptr = wasm.wm_style_json(inst, i);
      const bytes = new Uint8Array(wasm.memory.buffer, ptr, wasm.wm_text_len(inst));
      out.push(JSON.parse(dec.decode(bytes)));
    }
    return out;
  }

  function applyLive() {
    wasm.wm_set_speed(inst, settings.speed * Math.PI / 180);
    wasm.wm_set_clockwise(inst, settings.clockwise ? 1 : 0);
    wasm.wm_set_trail_seconds(inst, settings.trail);
    wasm.wm_set_max_sounds_per_sec(inst, settings.sound ? settings.maxSounds : 0);
    if (master) master.gain.setTargetAtTime(volumeGain(), actx.currentTime, 0.05);
    updateSoundHint();
  }
  function resetSim() {
    wasm.wm_reset(inst, settings.points, settings.seed >>> 0, settings.start);
  }

  // ---- sizing and pre-rendered layers -----------------------------------------------------
  // Symmetric styles draw every layer many times; they render at 1x density to stay smooth.
  const targetDpr = () => Math.min(style && style.symmetry > 1 ? 1 : 2, window.devicePixelRatio || 1);

  function resize() {
    dpr = targetDpr();
    W = Math.max(1, window.innerWidth);
    H = Math.max(1, window.innerHeight);
    M = Math.min(W, H);
    diag = Math.hypot(W, H);
    canvas.width = Math.round(W * dpr);
    canvas.height = Math.round(H * dpr);
    if (inst) wasm.wm_resize(inst, W, H);
    if (style) rebuildAssets();
  }

  function rebuildAssets() {
    buildBackground();
    buildOverlay();
    buildFlashSprite();
    buildStars();
  }

  function buildBackground() {
    bgCanvas.width = canvas.width;
    bgCanvas.height = canvas.height;
    const b = bgCtx;
    b.setTransform(dpr, 0, 0, dpr, 0, 0);
    const g = b.createLinearGradient(0, 0, 0, H);
    g.addColorStop(0, css(style.background));
    g.addColorStop(1, css(style.background2));
    b.fillStyle = g;
    b.fillRect(0, 0, W, H);
    if (style.grid !== 'none' && style.grid_color[3] > 0) drawGrid(b);
    if (style.paper > 0) drawPaper(b, Math.min(1, style.paper));
  }

  // Static paper texture (style.paper, 0..1), drawn once into the background: a cloudy
  // formation, the tooth of rough paper and fine grain, as grey noise in 'soft-light' (mid grey
  // changes nothing), plus a few fibres. Seeded, so it looks the same after every rebuild.
  function drawPaper(b, amount) {
    let seed = 0x2545F491;
    const rnd = () => { seed ^= seed << 13; seed ^= seed >>> 17; seed ^= seed << 5; return (seed >>> 0) / 4294967296; };
    const noise = (w, h, contrast) => {
      const c = document.createElement('canvas');
      c.width = w; c.height = h;
      const x = c.getContext('2d'), img = x.createImageData(w, h), d = img.data;
      for (let i = 0; i < d.length; i += 4) {
        d[i] = d[i + 1] = d[i + 2] = 128 + (rnd() - 0.5) * 255 * contrast;
        d[i + 3] = 255;
      }
      x.putImageData(img, 0, 0);
      return c;
    };
    const cw = canvas.width, ch = canvas.height;
    b.save();
    b.setTransform(1, 0, 0, 1, 0, 0);
    b.globalCompositeOperation = 'soft-light';
    b.imageSmoothingEnabled = true;
    b.imageSmoothingQuality = 'high';
    // formation (large soft clouds), then tooth (small bumps), each scaled up smoothly
    for (const [cell, alpha] of [[110, 0.3], [24, 0.4], [6, 0.5]]) {
      const s = cell * dpr;
      b.globalAlpha = amount * alpha;
      b.drawImage(noise(Math.ceil(cw / s) + 1, Math.ceil(ch / s) + 1, 1), 0, 0, (Math.ceil(cw / s) + 1) * s, (Math.ceil(ch / s) + 1) * s);
    }
    // fine grain, one noise value per pixel, tiled
    b.globalAlpha = amount * 0.45;
    b.fillStyle = b.createPattern(noise(256, 256, 0.6), 'repeat');
    b.fillRect(0, 0, cw, ch);
    b.restore();
    // fibres: short, slightly bent strokes, some darker and some lighter than the paper
    b.save();
    b.lineCap = 'round';
    b.lineWidth = 0.7;
    const n = Math.round((W * H) / 9000 * amount);
    const dark = new Path2D(), light = new Path2D();
    for (let i = 0; i < n; i++) {
      const x = rnd() * W, y = rnd() * H, a = rnd() * TAU, len = 6 + rnd() * 18, bend = (rnd() - 0.5) * len * 0.6;
      const ex = x + Math.cos(a) * len, ey = y + Math.sin(a) * len;
      const p = i % 3 === 0 ? dark : light;
      p.moveTo(x, y);
      p.quadraticCurveTo((x + ex) / 2 - Math.sin(a) * bend, (y + ey) / 2 + Math.cos(a) * bend, ex, ey);
    }
    b.strokeStyle = `rgba(110,90,60,${(0.07 * amount).toFixed(3)})`;
    b.stroke(dark);
    b.strokeStyle = `rgba(255,255,255,${(0.35 * amount).toFixed(3)})`;
    b.stroke(light);
    b.restore();
  }

  function drawGrid(b) {
    const c = style.grid_color;
    b.lineWidth = 1;
    if (style.grid === 'square') {
      const s = Math.max(8, style.grid_spacing * M);
      b.strokeStyle = css(c);
      b.beginPath();
      for (let x = (W / 2) % s; x < W; x += s) { b.moveTo(x + 0.5, 0); b.lineTo(x + 0.5, H); }
      for (let y = (H / 2) % s; y < H; y += s) { b.moveTo(0, y + 0.5); b.lineTo(W, y + 0.5); }
      b.stroke();
    } else if (style.grid === 'graticule') {
      const gw = W * 0.92, gh = H * 0.88, x0 = (W - gw) / 2, y0 = (H - gh) / 2;
      const dx = gw / 10, dy = gh / 8;
      b.strokeStyle = css(c);
      b.beginPath();
      for (let i = 0; i <= 10; i++) { b.moveTo(x0 + i * dx, y0); b.lineTo(x0 + i * dx, y0 + gh); }
      for (let j = 0; j <= 8; j++) { b.moveTo(x0, y0 + j * dy); b.lineTo(x0 + gw, y0 + j * dy); }
      b.stroke();
      b.strokeStyle = css(c, 1.8);
      b.beginPath();
      const cx = W / 2, cy = H / 2;
      for (let i = 0; i <= 50; i++) { const x = x0 + i * dx / 5; b.moveTo(x, cy - 4); b.lineTo(x, cy + 4); }
      for (let j = 0; j <= 40; j++) { const y = y0 + j * dy / 5; b.moveTo(cx - 4, y); b.lineTo(cx + 4, y); }
      b.stroke();
    } else if (style.grid === 'floor') {
      const horizon = H * 0.62, cx = W / 2;
      const sun = b.createRadialGradient(cx, horizon, 0, cx, horizon, H * 0.45);
      sun.addColorStop(0, css(c, 0.9));
      sun.addColorStop(1, css(c, 0));
      b.fillStyle = sun;
      b.fillRect(0, 0, W, horizon);
      const s = Math.max(12, style.grid_spacing * M * 2);
      const n = Math.ceil((W * 1.5) / s);
      b.strokeStyle = css(c);
      b.beginPath();
      for (let i = -n; i <= n; i++) { b.moveTo(cx, horizon); b.lineTo(cx + i * s, H); }
      b.stroke();
      const K = 14;
      for (let k = 1; k <= K; k++) {
        const y = horizon + (H - horizon) * Math.pow(k / K, 2.2);
        b.strokeStyle = css(c, 0.25 + 0.75 * k / K);
        b.beginPath(); b.moveTo(0, y); b.lineTo(W, y); b.stroke();
      }
      b.strokeStyle = css(c, 2.5);
      b.beginPath(); b.moveTo(0, horizon); b.lineTo(W, horizon); b.stroke();
    }
  }

  function buildOverlay() {
    overlayCanvas.width = canvas.width;
    overlayCanvas.height = canvas.height;
    const o = ovCtx;
    o.setTransform(dpr, 0, 0, dpr, 0, 0);
    o.clearRect(0, 0, W, H);
    hasOverlay = false;
    if (style.vignette > 0) {
      const dark = [style.background2[0] * 0.25, style.background2[1] * 0.25, style.background2[2] * 0.25, 1];
      const g = o.createRadialGradient(W / 2, H / 2, M * 0.25, W / 2, H / 2, diag * 0.62);
      g.addColorStop(0, css(dark, 0));
      g.addColorStop(1, css(dark, style.vignette));
      o.fillStyle = g;
      o.fillRect(0, 0, W, H);
      hasOverlay = true;
    }
    if (style.scanlines > 0) {
      o.fillStyle = `rgba(0,0,0,${style.scanlines})`;
      for (let y = 0; y < H; y += 3) o.fillRect(0, y, W, 1);
      hasOverlay = true;
    }
  }

  function buildFlashSprite() {
    const size = 128;
    flashSprite.width = flashSprite.height = size;
    const s = flashSprite.getContext('2d');
    s.clearRect(0, 0, size, size);
    const c = style.flash;
    const g = s.createRadialGradient(size / 2, size / 2, 0, size / 2, size / 2, size / 2);
    g.addColorStop(0, css([c[0], c[1], c[2], 1]));
    g.addColorStop(0.3, css([c[0], c[1], c[2], 0.35]));
    g.addColorStop(1, css([c[0], c[1], c[2], 0]));
    s.fillStyle = g;
    s.fillRect(0, 0, size, size);
  }

  function buildStars() {
    stars = [];
    const n = Math.min(900, Math.round(style.stars * (W * H) / (1920 * 1080)));
    let seed = 0x9E3779B9;
    const rnd = () => { seed ^= seed << 13; seed ^= seed >>> 17; seed ^= seed << 5; return (seed >>> 0) / 4294967296; };
    for (let i = 0; i < n; i++) {
      stars.push({ x: rnd() * W, y: rnd() * H, r: 0.35 + Math.pow(rnd(), 3) * 1.3,
        a: 0.25 + rnd() * 0.7, ph: rnd() * TAU, sp: 0.4 + rnd() * 1.8 });
    }
  }

  // ---- drawing ----------------------------------------------------------------------------
  function bucket(map, key) {
    let p = map.get(key);
    if (!p) { p = new Path2D(); map.set(key, p); }
    return p;
  }

  function drawStars(t) {
    if (stars.length === 0) return;
    const B = 6;
    const paths = Array.from({ length: B }, () => new Path2D());
    for (const s of stars) {
      const a = s.a * (0.6 + 0.4 * Math.sin(t * s.sp + s.ph));
      paths[Math.min(B - 1, Math.floor(a * B))].rect(s.x - s.r, s.y - s.r, s.r * 2, s.r * 2);
    }
    ctx.globalCompositeOperation = 'source-over';
    for (let b = 0; b < B; b++) {
      ctx.fillStyle = `rgba(226,233,255,${((b + 0.5) / B).toFixed(3)})`;
      ctx.fill(paths[b]);
    }
  }

  // Wedges swept by the line, grouped by (hue, alpha) so a whole trail needs only a few fills.
  // Within a bucket, adjacent wedges merge into one shape, so there are no seams.
  function drawSweeps(fr) {
    const T = fr.f[F.TRAIL], c = style.sweep;
    if (T <= 0 || fr.ns === 0 || c[3] <= 0) return;
    const f = fr.f, R = diag * 2, maxChunk = Math.PI / 4, useHue = hueOn(HUE.SWEEP), power = style.trail_power;
    const buckets = new Map();
    for (let k = 0; k < fr.ns; k++) {
      const o = fr.sOff + k * SW;
      const life = 1 - f[o + 4] / T;
      if (life <= 0) continue;
      const as = Math.ceil(Math.pow(life, power) * ALPHA_STEPS);
      if (as <= 0) continue;
      const px = f[o], py = f[o + 1];
      let start = f[o + 2], delta = f[o + 3];
      if (delta < 0) { start += delta; delta = -delta; } // same winding for every triangle
      const hs = useHue ? Math.round(orient(start + delta * 0.5) * HUE_STEPS) : 0;
      const path = bucket(buckets, hs * 64 + as);
      const steps = Math.max(1, Math.ceil(delta / maxChunk));
      let ca = Math.cos(start) * R, sa = Math.sin(start) * R;
      for (let s = 1; s <= steps; s++) {
        const a1 = start + (delta * s) / steps, cb = Math.cos(a1) * R, sb = Math.sin(a1) * R;
        path.moveTo(px, py); path.lineTo(px + ca, py + sa); path.lineTo(px + cb, py + sb); path.closePath();
        path.moveTo(px, py); path.lineTo(px - ca, py - sa); path.lineTo(px - cb, py - sb); path.closePath();
        ca = cb; sa = sb;
      }
    }
    const g = settings.glow;
    if (c[3] * g < 0.002) return;
    for (const [key, path] of buckets) {
      const a = ((key & 63) / ALPHA_STEPS) * g;
      ctx.fillStyle = useHue ? hsla((key >> 6) / HUE_STEPS, c[3] * a) : css(c, a);
      ctx.fill(path);
    }
  }

  function drawChords(fr) {
    const T = fr.f[F.CHORD_SECONDS], c = style.chords;
    if (T <= 0 || fr.nc === 0 || c[3] <= 0) return;
    const f = fr.f, useHue = hueOn(HUE.CHORDS), R = diag * 2, extend = style.chord_extend;
    const buckets = new Map();
    for (let k = 0; k < fr.nc; k++) {
      const o = fr.cOff + k * CH;
      const life = 1 - f[o + 4] / T;
      if (life <= 0) continue;
      const as = Math.ceil(Math.pow(life, 1.5) * ALPHA_STEPS);
      const x1 = f[o], y1 = f[o + 1];
      let dx = f[o + 2] - x1, dy = f[o + 3] - y1;
      const hs = useHue ? Math.round(orient(Math.atan2(dy, dx)) * HUE_STEPS) : 0;
      const path = bucket(buckets, hs * 64 + as);
      if (extend) {
        const len = Math.hypot(dx, dy) || 1;
        dx = (dx / len) * R; dy = (dy / len) * R;
        path.moveTo(x1 - dx, y1 - dy); path.lineTo(x1 + dx, y1 + dy);
      } else {
        path.moveTo(x1, y1); path.lineTo(x1 + dx, y1 + dy);
      }
    }
    ctx.lineCap = 'round';
    ctx.lineWidth = Math.max(0.6, style.chord_width * M);
    for (const [key, path] of buckets) {
      const a = (key & 63) / ALPHA_STEPS;
      ctx.strokeStyle = useHue ? hsla((key >> 6) / HUE_STEPS, c[3] * a) : css(c, a);
      ctx.stroke(path);
    }
  }

  function drawRipples(fr) {
    const T = fr.f[F.RIPPLE_SECONDS], c = style.ripples;
    if (T <= 0 || fr.nr === 0 || c[3] * settings.glow < 0.002) return;
    const f = fr.f, useHue = hueOn(HUE.RIPPLES), maxR = style.ripple_radius * M, g = settings.glow;
    const lw = Math.max(1, 0.0016 * M);
    if (style.ripple_bloom) { drawBlooms(fr, T, c, useHue, maxR, g, lw); return; }
    for (let k = 0; k < fr.nr; k++) {
      const o = fr.rOff + k * RP;
      const u = f[o + 2] / T;
      if (u >= 1) continue;
      const x = f[o], y = f[o + 1], t = f[o + 3] / NOTE_MAX;
      const r = 2 + maxR * (1 - Math.pow(1 - u, 3));
      const a = Math.pow(1 - u, 2) * g;
      ctx.strokeStyle = useHue ? hsla(t, c[3] * a) : css(c, a);
      ctx.lineWidth = lw * (1 - 0.6 * u);
      ctx.beginPath();
      ctx.arc(x, y, r, 0, TAU);
      if (u < 0.75) { ctx.moveTo(x + r * 0.62, y); ctx.arc(x, y, r * 0.62, 0, TAU); }
      ctx.stroke();
    }
  }

  // Watercolour blooms (style.ripple_bloom): a drop of pigment per hit. It spreads quickly as an
  // irregular disc, then dries: the wash pales while the pigment that ran to the edge stays as a
  // darker rim, and finally everything fades. The wobbly outline is seeded from the position, so
  // a bloom keeps its shape while it lives.
  const BLOOM_SEGMENTS = 48;
  function drawBlooms(fr, T, c, useHue, maxR, g, lw) {
    const f = fr.f;
    for (let k = 0; k < fr.nr; k++) {
      const o = fr.rOff + k * RP;
      const u = f[o + 2] / T;
      if (u >= 1) continue;
      const x = f[o], y = f[o + 1], t = f[o + 3] / NOTE_MAX;
      const spread = 1 - Math.pow(1 - Math.min(1, u / 0.15), 3);
      const dry = Math.min(1, u / 0.5);
      const life = u < 0.45 ? 1 : 1 - Math.pow((u - 0.45) / 0.55, 1.5);
      let h = Math.sin(x * 12.9898 + y * 78.233) * 43758.5453;
      h -= Math.floor(h);
      const r = maxR * (0.75 + 0.5 * ((h * 7.31) % 1)) * (0.3 + 0.7 * spread);
      const p1 = h * TAU, p2 = h * 57.3, p3 = h * 133.7, w = 0.6 + 0.8 * ((h * 3.17) % 1);
      const path = new Path2D();
      for (let i = 0; i <= BLOOM_SEGMENTS; i++) {
        const th = (i / BLOOM_SEGMENTS) * TAU;
        const rr = r * (1 + w * (0.06 * Math.sin(2 * th + p1) + 0.05 * Math.sin(5 * th + p2) + 0.02 * Math.sin(9 * th + p3)));
        const px = x + Math.cos(th) * rr, py = y + Math.sin(th) * rr;
        if (i === 0) path.moveTo(px, py); else path.lineTo(px, py);
      }
      path.closePath();
      const wash = life * g * (0.5 - 0.3 * dry), rim = life * g * (0.35 + 0.65 * dry);
      // the wash is paler in the middle, where the water carried the pigment away
      const grad = ctx.createRadialGradient(x, y, 0, x, y, r);
      grad.addColorStop(0, useHue ? hsla(t, c[3] * wash * 0.45) : css(c, wash * 0.45));
      grad.addColorStop(1, useHue ? hsla(t, c[3] * wash) : css(c, wash));
      ctx.fillStyle = grad;
      ctx.fill(path);
      ctx.strokeStyle = useHue ? hsla(t, c[3] * rim) : css(c, rim);
      ctx.lineWidth = lw * (0.8 + 0.6 * dry);
      ctx.stroke(path);
    }
  }

  function drawLine(fr) {
    const a = fr.angle, R = diag * 2, dx = Math.cos(a) * R, dy = Math.sin(a) * R, t = orient(a);
    const path = new Path2D();
    path.moveTo(fr.px - dx, fr.py - dy);
    path.lineTo(fr.px + dx, fr.py + dy);
    ctx.lineCap = 'round';
    const passes = style.glow_passes, g = settings.glow;
    if (g * style.glow[3] > 0.002) {
      for (let i = 0; i < passes; i++) {
        ctx.lineWidth = Math.max(2, style.glow_width * M * ((passes - i) / passes));
        ctx.strokeStyle = paint(HUE.GLOW, style.glow, t, g);
        ctx.stroke(path);
      }
    }
    ctx.lineWidth = Math.max(1, style.line_width * M);
    ctx.strokeStyle = paint(HUE.LINE, style.line, t, 1);
    ctx.stroke(path);
  }

  function addShape(path, shape, x, y, r) {
    switch (shape) {
      case 'square': path.rect(x - r, y - r, 2 * r, 2 * r); break;
      case 'cross': path.moveTo(x - r, y); path.lineTo(x + r, y); path.moveTo(x, y - r); path.lineTo(x, y + r); break;
      default: path.moveTo(x + r, y); path.arc(x, y, r, 0, TAU);
    }
  }

  function drawPoints(fr) {
    const f = fr.f, shape = style.point_shape;
    const r = Math.max(1.5, style.point_radius * M);
    const stroked = shape === 'cross' || shape === 'ring';

    // flash glows, pre-rendered sprite
    const fg = settings.glow * style.flash[3];
    if (fg > 0.002) {
      ctx.globalCompositeOperation = BLEND[style.blend] || 'source-over';
      const fr2 = style.flash_radius * M;
      for (let i = 0; i < fr.n; i++) {
        const o = fr.pOff + i * PT, flash = f[o + 2];
        if (flash < 0.02) continue;
        const rad = r + fr2 * (0.4 + 0.6 * flash);
        ctx.globalAlpha = clamp01(flash * fg);
        ctx.drawImage(flashSprite, f[o] - rad, f[o + 1] - rad, rad * 2, rad * 2);
      }
      ctx.globalAlpha = 1;
    }

    // points, one path per color group
    const colors = [style.point, style.point_unvisited, style.side_left, style.side_right];
    const groups = [null, null, null, null];
    const spikes = shape === 'star' ? new Path2D() : null;
    for (let i = 0; i < fr.n; i++) {
      const o = fr.pOff + i * PT, x = f[o], y = f[o + 1], side = f[o + 5];
      let gi = f[o + 3] > 0 ? 0 : 1;
      if (settings.colorSides && side !== 0) gi = side < 0 ? 2 : 3;
      addShape(groups[gi] || (groups[gi] = new Path2D()), shape, x, y, r);
      if (spikes) {
        const s = r * 3.2;
        spikes.moveTo(x - s, y); spikes.lineTo(x + s, y);
        spikes.moveTo(x, y - s); spikes.lineTo(x, y + s);
      }
    }
    ctx.globalCompositeOperation = style.blend === 'multiply' ? 'multiply' : 'source-over';
    ctx.lineWidth = Math.max(1, r * 0.45);
    for (let gi = 0; gi < 4; gi++) {
      if (!groups[gi]) continue;
      if (stroked) { ctx.strokeStyle = css(colors[gi]); ctx.stroke(groups[gi]); } else { ctx.fillStyle = css(colors[gi]); ctx.fill(groups[gi]); }
    }
    if (spikes) {
      ctx.strokeStyle = css(style.point, 0.35);
      ctx.lineWidth = 0.8;
      ctx.stroke(spikes);
    }

    // pivot
    const pr = Math.max(3, style.pivot_radius * M);
    ctx.fillStyle = css(style.pivot);
    ctx.beginPath(); ctx.arc(fr.px, fr.py, pr, 0, TAU); ctx.fill();
    ctx.strokeStyle = css(style.pivot, 0.45);
    ctx.lineWidth = 1.5;
    ctx.beginPath(); ctx.arc(fr.px, fr.py, pr + 4, 0, TAU); ctx.stroke();
  }

  function drawCounts(fr) {
    const f = fr.f, r = Math.max(1.5, style.point_radius * M);
    ctx.font = '11px ui-monospace, Consolas, monospace';
    ctx.fillStyle = css(style.text);
    for (let i = 0; i < fr.n; i++) {
      const o = fr.pOff + i * PT;
      ctx.fillText(String(f[o + 3]), f[o] + r + 3, f[o + 1] - r - 2);
    }
  }

  // n-fold rotation (and mirroring) about the screen center; identity for normal styles.
  function withSymmetry(fn) {
    const n = Math.max(1, style.symmetry | 0), mirror = !!style.mirror;
    if (n === 1 && !mirror) { fn(); return; }
    const cx = W / 2, cy = H / 2;
    for (let k = 0; k < n; k++) {
      for (const s of mirror ? [1, -1] : [1]) {
        const ang = (k * TAU) / n, A = Math.cos(ang), B = Math.sin(ang), C = -B * s, D = A * s;
        ctx.setTransform(dpr * A, dpr * B, dpr * C, dpr * D, dpr * (cx - A * cx - C * cy), dpr * (cy - B * cx - D * cy));
        fn();
      }
    }
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  }

  function draw(fr, now, realDt) {
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.globalAlpha = 1;
    ctx.globalCompositeOperation = 'source-over';
    ctx.drawImage(bgCanvas, 0, 0);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    drawStars(now / 1000);
    const blend = BLEND[style.blend] || 'source-over';
    withSymmetry(() => {
      ctx.globalCompositeOperation = blend;
      drawSweeps(fr);
      drawChords(fr);
      drawRipples(fr);
      drawLine(fr);
      drawPoints(fr);
    });
    ctx.globalCompositeOperation = 'source-over';
    if (settings.showCounts) drawCounts(fr);
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    if (hasOverlay) ctx.drawImage(overlayCanvas, 0, 0);
    if (fade > 0) {
      ctx.globalAlpha = fade * fade;
      ctx.drawImage(snapCanvas, 0, 0, canvas.width, canvas.height);
      ctx.globalAlpha = 1;
      fade = Math.max(0, fade - realDt / FADE_SECONDS);
    }
  }

  // ---- audio ------------------------------------------------------------------------------
  let actx = null;
  let master = null;
  let voices = 0;
  const buffers = new Map();
  const MAX_VOICES = 24;
  const volumeGain = () => Math.pow(settings.volume / 100, 2) * 0.5;

  function unlockAudio() {
    if (!settings.sound) return;
    if (!actx) {
      const AC = window.AudioContext || window.webkitAudioContext;
      if (!AC) return;
      actx = new AC();
      // A gentle compressor keeps many simultaneous hits from clipping or sounding harsh.
      const comp = actx.createDynamicsCompressor();
      comp.threshold.value = -18; comp.knee.value = 12; comp.ratio.value = 4;
      comp.attack.value = 0.003; comp.release.value = 0.25;
      master = actx.createGain();
      master.gain.value = volumeGain();
      master.connect(comp);
      comp.connect(actx.destination);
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
      const samples = view(wasm.wm_audio_ptr(inst), len); // after render: memory may have grown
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
    gain.gain.value = 0.5;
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
    for (const e of events) playNote(e.note, e.pan, now + Math.max(0, 0.03 - (dt - e.time)));
  }

  // ---- frame loop -------------------------------------------------------------------------
  function readFrame() {
    const f = view(wasm.wm_frame(inst), wasm.wm_frame_len(inst));
    const n = f[F.N], ne = f[F.EVENTS], ns = f[F.SWEEPS], nc = f[F.CHORDS], nr = f[F.RIPPLES];
    const pOff = F.HEADER, eOff = pOff + n * PT, sOff = eOff + ne * EV, cOff = sOff + ns * SW, rOff = cOff + nc * CH;
    const pv = pOff + f[F.PIVOT] * PT;
    return { f, n, ne, ns, nc, nr, pOff, eOff, sOff, cOff, rOff, px: f[pv], py: f[pv + 1], angle: f[F.ANGLE] };
  }

  function updateStats(fr) {
    statsEl.classList.toggle('hidden', !settings.showStats);
    if (!settings.showStats || statsTick++ % 8 !== 0) return;
    const f = fr.f;
    let minV = Infinity, maxV = 0;
    for (let i = 0; i < fr.n; i++) {
      const v = f[fr.pOff + i * PT + 3];
      if (v < minV) minV = v;
      if (v > maxV) maxV = v;
    }
    const onLine = f[F.ON_LINE] ? `  (+${f[F.ON_LINE]} auf Linie)` : '';
    statsEl.textContent = [
      `Stil             ${style.name}`,
      `Punkte           ${fr.n}`,
      `Drehpunktwechsel ${f[F.HITS]}`,
      `Halbe Drehungen  ${f[F.HALF_TURNS]}`,
      `Besucht          ${f[F.VISITED]} / ${fr.n}`,
      `Besuche min/max  ${minV} / ${maxV}`,
      `Seiten           L ${f[F.LEFT]}  R ${f[F.RIGHT]}${onLine}`,
      `${paused ? 'PAUSE' : `${fmtSpeed(settings.speed)}`} · ${fps.toFixed(0)} fps · Zeichnen ${drawMs.toFixed(2)} ms`,
    ].join('\n');
  }

  // Draw, then play the frame's events. Events are copied first: rendering a note can grow
  // wasm memory, which detaches the frame view.
  function present(stepDt, realDt, now) {
    const fr = readFrame();
    const t0 = performance.now();
    draw(fr, now, realDt);
    drawMs = drawMs * 0.9 + (performance.now() - t0) * 0.1;
    updateStats(fr);
    const events = [];
    for (let k = 0; k < fr.ne; k++) {
      const o = fr.eOff + k * EV;
      if (fr.f[o + 5] > 0.5) events.push({ time: fr.f[o + 2], note: fr.f[o + 3], pan: fr.f[o + 4] });
    }
    playEvents(events, stepDt);
  }

  let last = performance.now();
  function tick(now) {
    const dt = Math.min(0.1, Math.max(0, (now - last) / 1000));
    last = now;
    if (dt > 0) fps = fps * 0.95 + (1 / dt) * 0.05;
    if (resizeQueued) { resizeQueued = false; resize(); }
    if (resetQueued) { resetQueued = false; resetSim(); }
    const stepDt = paused ? 0 : dt;
    wasm.wm_step(inst, stepDt); // dt = 0 while paused clears stale events
    present(stepDt, dt, now);
    requestAnimationFrame(tick);
  }

  // ---- UI ---------------------------------------------------------------------------------
  let toastTimer = 0;
  function toast(msg) {
    const el = $('toast');
    el.textContent = msg;
    el.classList.add('show');
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => el.classList.remove('show'), 1800);
  }
  const fmtSpeed = (v) => `${Number.isInteger(v) ? v : v.toFixed(1)}°/s`;

  function setStyle(index, announce) {
    index = ((index % styles.length) + styles.length) % styles.length;
    if (style) {
      snapCanvas.width = canvas.width;
      snapCanvas.height = canvas.height;
      snapCtx.drawImage(canvas, 0, 0);
      fade = 1;
    }
    settings.style = index;
    style = styles[index];
    wasm.wm_set_style(inst, index);
    if (targetDpr() !== dpr) resize(); else rebuildAssets();
    $('style').value = String(index);
    $('styleInfo').textContent = style.description;
    saveSettings();
    if (announce) toast(`${index + 1} · ${style.name}`);
  }

  function setPaused(p) {
    paused = p;
    $('pause').textContent = paused ? 'Weiter' : 'Pause';
  }
  function nextHit() {
    setPaused(true);
    unlockAudio();
    wasm.wm_step_to_next_hit(inst);
    present(0, 0, performance.now());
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
    const sel = $('style');
    const normal = document.createElement('optgroup');
    normal.label = 'Stile';
    const experimental = document.createElement('optgroup');
    experimental.label = 'Experimentell';
    styles.forEach((s, i) => {
      const o = document.createElement('option');
      o.value = String(i);
      o.textContent = `${i + 1} · ${s.name}`;
      (s.experimental ? experimental : normal).appendChild(o);
    });
    sel.append(normal, experimental);
    sel.addEventListener('change', () => setStyle(Number(sel.value), false));
    $('stylePrev').addEventListener('click', () => setStyle(settings.style - 1, false));
    $('styleNext').addEventListener('click', () => setStyle(settings.style + 1, false));

    const ranges = [
      ['points', (v) => String(v), true],
      ['speed', fmtSpeed, false],
      ['volume', (v) => `${v}%`, false],
      ['maxSounds', (v) => `${v}/s`, false],
      ['trail', (v) => (v > 0 ? `${v.toFixed(2)} s` : 'aus'), false],
      ['glow', (v) => `${Math.round(v * 100)}%`, false],
    ];
    for (const [key, fmt, resets] of ranges) {
      const input = $(key), out = $(`${key}Out`);
      const [lo, hi, step] = RANGES[key];
      input.min = lo; input.max = hi; input.step = step;
      input.value = settings[key];
      out.textContent = fmt(settings[key]);
      input.addEventListener('input', () => {
        settings[key] = Number(input.value);
        out.textContent = fmt(settings[key]);
        saveSettings();
        if (resets) resetQueued = true; else applyLive();
      });
    }

    const selects = [
      ['direction', 'clockwise', (v) => v === '1', (v) => (v ? '1' : '0'), false],
      ['start', 'start', Number, String, true],
      ['instrument', 'instrument', Number, String, false],
    ];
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
      const errors = { '-1': 'Außerhalb der Fläche', '-2': 'Zu nah an einem anderen Punkt',
        '-3': 'Fast auf einer Geraden mit zwei anderen Punkten', '-4': 'Maximale Punktzahl erreicht' };
      toast(r >= 0 ? `Punkt #${r} hinzugefügt` : errors[r]);
    });

    window.addEventListener('keydown', (e) => {
      unlockAudio();
      if (e.target instanceof HTMLInputElement || e.target instanceof HTMLSelectElement) return;
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      if (e.key >= '0' && e.key <= '9') {
        const i = (Number(e.key) + 9) % 10; // 1-9 select styles 1-9, 0 selects style 10
        if (i < styles.length) setStyle(i, true);
        return;
      }
      switch (e.key) {
        case 'ArrowRight': setStyle(settings.style + 1, true); break;
        case 'ArrowLeft': setStyle(settings.style - 1, true); break;
        case ' ': setPaused(!paused); e.preventDefault(); break;
        default:
          switch (e.key.toLowerCase()) {
            case 'n': nextHit(); break;
            case 'r': randomSeed(); break;
            case 'h': setPanel($('panel').classList.contains('hidden')); break;
            case 'm':
              settings.sound = !settings.sound;
              $('sound').checked = settings.sound;
              saveSettings();
              if (settings.sound) unlockAudio();
              applyLive();
              toast(settings.sound ? 'Ton an' : 'Ton aus');
              break;
            default: break;
          }
      }
    });
    window.addEventListener('resize', () => { resizeQueued = true; });
  }

  // Debug benchmark (browser console): draws `frames` frames back to back for each style and
  // forces the GPU to finish, so the result includes rasterization. Returns ms per frame.
  window.windmillBench = (frames = 120) => {
    const result = {};
    const keep = settings.style;
    for (let i = 0; i < styles.length; i++) {
      setStyle(i, false);
      fade = 0;
      for (let k = 0; k < 90; k++) wasm.wm_step(inst, 1 / 60); // let trails and effects build up
      ctx.getImageData(0, 0, 1, 1);
      const t0 = performance.now();
      for (let k = 0; k < frames; k++) {
        wasm.wm_step(inst, 1 / 60);
        draw(readFrame(), performance.now(), 1 / 60);
      }
      ctx.getImageData(0, 0, 1, 1);
      result[styles[i].name] = +((performance.now() - t0) / frames).toFixed(2);
    }
    setStyle(keep, false);
    fade = 0;
    return result;
  };

  function fail(msg) {
    const el = $('error');
    el.textContent = msg;
    el.style.display = 'grid';
  }

  async function main() {
    if (typeof window.WINDMILL_WASM_BASE64 !== 'string') {
      fail('windmill_wasm.js fehlt. Erst build_web.ps1 ausführen, dann neu laden.');
      return;
    }
    const bin = atob(window.WINDMILL_WASM_BASE64);
    const bytes = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
    const { instance } = await WebAssembly.instantiate(bytes, {});
    wasm = instance.exports;
    if (wasm.wm_layout_version() !== LAYOUT_VERSION) {
      fail('Frame-Layout von app.js und wasm passen nicht zusammen. Mit build_web.ps1 neu bauen.');
      return;
    }
    resize();
    inst = wasm.wm_create(W, H, settings.points, settings.seed >>> 0, settings.start);
    styles = readStyles();
    initUi();
    setStyle(Math.min(styles.length - 1, Math.max(0, settings.style | 0)), false);
    fade = 0;
    applyLive();
    requestAnimationFrame((t) => { last = t; tick(t); });
  }

  main().catch((err) => fail(`Start fehlgeschlagen: ${err && err.message ? err.message : err}`));
})();
