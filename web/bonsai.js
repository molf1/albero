// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

// Living animated terminal-glyph bonsai on pure AMOLED black (#000000)

const FALL_CHARS = ["'", ',', '*', '~', '`'];
const CANOPY_CHARS = ['*', '~', ':', ';', '-', "'", '`', '+', 'x', '/', '\\', '.'];

function mulberry32(seed) {
  let a = seed >>> 0;
  return function () {
    a |= 0;
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function clamp(v, min, max) {
  return v < min ? min : v > max ? max : v;
}

function lerp(a, b, t) {
  return a + (b - a) * t;
}

function cubicBezier(p0, p1, p2, p3, t) {
  const u = 1 - t;
  const tt = t * t;
  const uu = u * u;
  return {
    x: uu * u * p0.x + 3 * uu * t * p1.x + 3 * u * tt * p2.x + tt * t * p3.x,
    y: uu * u * p0.y + 3 * uu * t * p1.y + 3 * u * tt * p2.y + tt * t * p3.y,
  };
}

function trunkPoint(t, H, bend) {
  const y = -t * H;
  const s1 = Math.sin(t * Math.PI * 1.35) * bend;
  const s2 = Math.sin(t * Math.PI * 2.5 - 0.5) * (bend * 0.28);
  return { x: s1 + s2, y };
}

function trunkTangent(t, H, bend) {
  const eps = 0.005;
  const a = trunkPoint(clamp(t - eps, 0, 1), H, bend);
  const b = trunkPoint(clamp(t + eps, 0, 1), H, bend);
  return Math.atan2(b.y - a.y, b.x - a.x);
}

function iceColor(tone, alpha, tint = [0, 0, 0]) {
  const lum = clamp(Math.round(tone * 248), 22, 250);
  const r = clamp(lum - 8 + tint[0], 0, 255);
  const g = clamp(lum - 1 + tint[1], 0, 255);
  const b = clamp(lum + 10 + tint[2], 0, 255);
  return `rgba(${r},${g},${b},${alpha.toFixed(3)})`;
}

export class LivingBonsai {
  constructor(canvas) {
    this.canvas = canvas;
    this.ctx = canvas.getContext('2d', { alpha: false });
    this.dpr = Math.min(window.devicePixelRatio || 1, 2);
    this.width = window.innerWidth;
    this.height = window.innerHeight;

    this.cells = [];
    this.mergeArcs = [];
    this.commitGems = [];
    this.leaves = [];
    this.insects = [];
    this.horizonWidth = 235;
    this.headNode = { x: 0, y: -280 };

    this.time = 0;
    this.lastTs = 0;
    this.rafId = null;
    this.reducedMotion = window.matchMedia?.('(prefers-reduced-motion: reduce)')?.matches || false;

    this.buildBonsai();
    this.resize();
    window.addEventListener('resize', () => this.resize());
  }

  buildBonsai() {
    const rng = mulberry32(446285);
    const H = 315;
    const bend = -26;
    const cellMap = new Map();
    const cellW = 7.6;
    const cellH = 10.4;

    const putCell = (wx, wy, ch, tone, alpha, prio, tint, swayAmp, revealDelay) => {
      const gx = Math.round(wx / cellW);
      const gy = Math.round(wy / cellH);
      const key = `${gx},${gy}`;
      const prev = cellMap.get(key);
      if (prev && prev.prio > prio) return;
      cellMap.set(key, {
        x: gx * cellW,
        y: gy * cellH,
        ch,
        tone,
        alpha,
        prio,
        tint,
        swayAmp,
        revealDelay,
        phase: rng() * Math.PI * 2,
      });
    };

    const pickBark = (ang) => {
      const absCos = Math.abs(Math.cos(ang));
      const sin = Math.sin(ang);
      if (absCos > 0.78) return rng() < 0.7 ? '-' : '~';
      if (absCos < 0.28) return rng() < 0.74 ? '|' : ':';
      if (Math.cos(ang) * sin > 0) return rng() < 0.72 ? '\\' : 'x';
      return rng() < 0.72 ? '/' : 'X';
    };

    // 1. Roots beneath soil line
    const rootCount = 13;
    for (let i = 0; i < rootCount; i++) {
      const side = i % 2 === 0 ? -1 : 1;
      const frac = Math.floor(i / 2) / Math.max(1, rootCount / 2);
      const startX = side * (2 + frac * 12);
      const len = 50 + rng() * 72;
      const flare = side * (0.44 + frac * 0.76 + rng() * 0.22);
      const steps = Math.ceil(len / 5.4);
      for (let s = 0; s <= steps; s++) {
        const u = s / steps;
        const rx = startX + Math.sin(u * 1.45) * len * flare * 0.85;
        const ry = 4 + Math.pow(u, 0.82) * len * 0.72;
        const ch = s < steps * 0.35 ? (side < 0 ? '/' : '\\') : (rng() < 0.4 ? '_' : (side < 0 ? '/' : '\\'));
        const fade = 1 - u * 0.56;
        putCell(rx, ry, ch, 0.76 * fade + 0.14, 0.84 * fade, 3, [2, 6, 12], 0, 0.05 + u * 0.25);
      }
    }

    // 2. Ground horizon pebbles
    for (let x = -this.horizonWidth; x <= this.horizonWidth; x += 9) {
      const dist = Math.abs(x) / this.horizonWidth;
      const fade = (1 - dist * dist) * 0.44;
      if (fade > 0.04 && rng() < 0.72) {
        const ch = rng() < 0.22 ? (rng() < 0.5 ? 'o' : '.') : '-';
        putCell(x, 3 + (rng() - 0.5) * 3, ch, 0.55, fade, 2, [0, 8, 12], 0, 0.04 + dist * 0.22);
      }
    }

    // 3. Sculpted S-curve trunk
    const trunkSteps = Math.ceil(H / 4.0);
    const baseHalfW = 19;
    for (let s = 0; s <= trunkSteps; s++) {
      const t = s / trunkSteps;
      const p = trunkPoint(t, H, bend);
      const ang = trunkTangent(t, H, bend);
      const nx = -Math.sin(ang);
      const ny = Math.cos(ang);
      const flare = t < 0.14 ? (1 - t / 0.14) * 9.5 : 0;
      const halfW = lerp(baseHalfW, 3.0, Math.pow(t, 0.78)) + flare;
      const cols = Math.max(1, Math.round(halfW / 3.7));

      for (let c = -cols; c <= cols; c++) {
        const offset = (c / Math.max(1, cols)) * halfW;
        const edge = Math.abs(c) / Math.max(1, cols);
        const ch = edge > 0.72 ? (ang < -1.55 ? '/' : '\\') : pickBark(ang);
        const tone = lerp(0.96, 0.48, edge * 0.7 + (1 - t) * 0.18);
        putCell(
          p.x + nx * offset,
          p.y + ny * offset,
          ch,
          tone,
          0.95 - edge * 0.18,
          7,
          [2, 4, 8],
          t * 0.28,
          0.08 + t * 0.52
        );
      }
    }

    // Foliage cloud helper
    const drawCanopyPad = (cx, cy, rx, ry, tint, density, baseDelay) => {
      const count = Math.round(((rx * ry) / 19.5) * density);
      for (let i = 0; i < count; i++) {
        const a = rng() * Math.PI * 2;
        const r = Math.pow(rng(), 0.56);
        let dy = Math.sin(a) * r * ry;
        if (dy > ry * 0.25) dy = ry * 0.25 - (dy - ry * 0.25) * 0.35;
        const dx = Math.cos(a) * r * rx;
        const rim = r > 0.7 ? 1.0 : 0.72;
        const ch = CANOPY_CHARS[Math.floor(rng() * CANOPY_CHARS.length)];
        const tone = lerp(0.46, 0.96, rim * (0.65 + rng() * 0.35));
        const alpha = lerp(0.42, 0.90, rim);
        putCell(cx + dx, cy + dy, ch, tone, alpha, 1, tint, 1.35, baseDelay + r * 0.28);
      }
    };

    // Crown pads
    const crownPt = trunkPoint(0.95, H, bend);
    drawCanopyPad(crownPt.x, crownPt.y - 16, 72, 34, [4, 10, 18], 1.18, 0.62);
    drawCanopyPad(crownPt.x - 30, crownPt.y - 3, 40, 19, [2, 8, 16], 0.92, 0.66);
    drawCanopyPad(crownPt.x + 32, crownPt.y - 5, 42, 19, [2, 8, 16], 0.92, 0.66);

    // 4. Organic bonsai boughs + subtle merge arcs + embedded commit diamonds
    const boughs = [
      { side: -1, t: 0.73, length: 0.28, angle: -0.46, mergedAt: null, tint: [8, 16, 26] },
      { side: 1, t: 0.68, length: 0.35, angle: 0.39, mergedAt: 0.89, tint: [10, 18, 28] },
      { side: -1, t: 0.56, length: 0.39, angle: -0.42, mergedAt: 0.86, tint: [4, 14, 22] },
      { side: 1, t: 0.51, length: 0.37, angle: 0.33, mergedAt: null, tint: [12, 16, 22] },
      { side: -1, t: 0.44, length: 0.34, angle: -0.30, mergedAt: null, tint: [8, 12, 24] },
      { side: 1, t: 0.38, length: 0.39, angle: 0.40, mergedAt: null, tint: [12, 16, 24] },
      { side: -1, t: 0.29, length: 0.33, angle: -0.34, mergedAt: null, tint: [6, 14, 24] },
    ];

    const commitGems = [];
    for (const st of [0.16, 0.36, 0.56, 0.74]) {
      const p = trunkPoint(st, H, bend);
      commitGems.push({ x: p.x, y: p.y, delay: 0.2 + st * 0.5 });
    }

    const mergeArcs = [];
    for (const br of boughs) {
      const origin = trunkPoint(br.t, H, bend);
      const len = br.length * 320;
      const tipX = origin.x + br.side * Math.cos(br.angle) * len;
      const tipY = origin.y - Math.abs(Math.sin(br.angle)) * len * 0.62 - 12;
      const cp1 = { x: origin.x + br.side * len * 0.42, y: origin.y - 6 };
      const cp2 = { x: tipX - br.side * len * 0.18, y: tipY + 14 };
      const p3 = { x: tipX, y: tipY };

      const steps = Math.ceil(len / 4.6);
      const baseDelay = 0.16 + br.t * 0.44;
      for (let s = 0; s <= steps; s++) {
        const u = s / steps;
        const pt = cubicBezier(origin, cp1, cp2, p3, u);
        const nxt = cubicBezier(origin, cp1, cp2, p3, clamp(u + 0.03, 0, 1));
        const ang = Math.atan2(nxt.y - pt.y, nxt.x - pt.x);
        const thick = lerp(5.6, 1.4, u);
        const halfC = Math.round(thick / 4);
        for (let c = -halfC; c <= halfC; c++) {
          putCell(
            pt.x,
            pt.y + c * 4.4,
            pickBark(ang),
            lerp(0.84, 0.56, u),
            0.88 - u * 0.16,
            6,
            br.tint,
            u * 0.65,
            baseDelay + u * 0.28
          );
        }
      }

      const gemPt = cubicBezier(origin, cp1, cp2, p3, 0.64);
      commitGems.push({ x: gemPt.x, y: gemPt.y, delay: baseDelay + 0.24 });

      const padRx = 45 + rng() * 18;
      const padRy = 18 + rng() * 8;
      drawCanopyPad(tipX + br.side * 8, tipY - 6, padRx, padRy, br.tint, 0.96, baseDelay + 0.22);

      if (typeof br.mergedAt === 'number') {
        const mPt = trunkPoint(br.mergedAt, H, bend);
        mergeArcs.push({
          p0: p3,
          p1: { x: lerp(tipX, mPt.x, 0.35), y: lerp(tipY, mPt.y, 0.72) - 24 },
          p2: { x: lerp(tipX, mPt.x, 0.75), y: mPt.y + 10 },
          p3: mPt,
          tint: br.tint,
        });
      }
    }

    this.headNode = trunkPoint(0.91, H, bend);

    // Sparse ambient falling leaves
    const leaves = [];
    for (let i = 0; i < 8; i++) {
      leaves.push({
        x: (rng() - 0.5) * 250,
        y: -H * (0.28 + rng() * 0.65),
        speed: 8.5 + rng() * 9.5,
        phase: rng() * Math.PI * 2,
        ch: FALL_CHARS[i % FALL_CHARS.length],
        startY: -H * (0.58 + rng() * 0.36),
      });
    }

    // Tiny crossing insects near crown
    const insects = [];
    for (let i = 0; i < 2; i++) {
      insects.push({
        cx: (rng() - 0.5) * 150,
        cy: -H * (0.68 + rng() * 0.24),
        rx: 26 + rng() * 32,
        ry: 10 + rng() * 13,
        speed: 0.42 + rng() * 0.34,
        phase: rng() * Math.PI * 2,
      });
    }

    this.cells = Array.from(cellMap.values());
    this.mergeArcs = mergeArcs;
    this.commitGems = commitGems;
    this.leaves = leaves;
    this.insects = insects;
  }

  resize() {
    this.dpr = Math.min(window.devicePixelRatio || 1, 2);
    this.width = window.innerWidth;
    this.height = window.innerHeight;
    this.canvas.width = Math.round(this.width * this.dpr);
    this.canvas.height = Math.round(this.height * this.dpr);
  }

  start() {
    if (this.rafId) return;
    const loop = (ts) => {
      const dt = this.lastTs ? Math.min(0.05, (ts - this.lastTs) / 1000) : 0.016;
      this.lastTs = ts;
      this.time += dt;
      this.update(dt);
      this.draw();
      this.rafId = requestAnimationFrame(loop);
    };
    this.rafId = requestAnimationFrame(loop);
  }

  update(dt) {
    if (this.reducedMotion) return;
    for (const leaf of this.leaves) {
      leaf.y += leaf.speed * dt;
      leaf.phase += dt * 1.05;
      leaf.x += Math.sin(leaf.phase) * 7 * dt;
      if (leaf.y > 16) {
        leaf.y = leaf.startY;
      }
    }
  }

  draw() {
    const ctx = this.ctx;
    ctx.setTransform(this.dpr, 0, 0, this.dpr, 0, 0);

    // Pure AMOLED black
    ctx.fillStyle = '#000000';
    ctx.fillRect(0, 0, this.width, this.height);

    const isNarrow = this.width <= 860;
    const treeSpanY = 470;
    const scale = isNarrow
      ? clamp((this.height * 0.56) / treeSpanY, 0.58, 1.0)
      : clamp((this.height * 0.78) / treeSpanY, 0.72, 1.32);

    const anchorX = isNarrow
      ? this.width * 0.5
      : clamp(this.width * 0.28, 185, this.width * 0.34);
    const anchorY = isNarrow
      ? this.height * 0.44
      : this.height * 0.54;

    ctx.save();
    ctx.translate(anchorX, anchorY);
    ctx.scale(scale, scale);
    ctx.translate(0, 128);

    const bloomTime = this.reducedMotion ? 10 : this.time;

    // Ground horizon hairline
    const hAlpha = clamp(bloomTime / 0.8, 0, 1) * 0.16;
    const grad = ctx.createLinearGradient(-this.horizonWidth, 0, this.horizonWidth, 0);
    grad.addColorStop(0, 'rgba(214,234,255,0)');
    grad.addColorStop(0.5, `rgba(214,234,255,${hAlpha.toFixed(3)})`);
    grad.addColorStop(1, 'rgba(214,234,255,0)');
    ctx.strokeStyle = grad;
    ctx.lineWidth = 1 / scale;
    ctx.beginPath();
    ctx.moveTo(-this.horizonWidth, 2);
    ctx.lineTo(this.horizonWidth, 2);
    ctx.stroke();

    // Subtle merge arcs
    const arcFade = clamp((bloomTime - 0.65) / 0.6, 0, 1);
    if (arcFade > 0.01) {
      ctx.save();
      ctx.setLineDash([4, 5]);
      ctx.lineWidth = 1;
      for (const arc of this.mergeArcs) {
        ctx.strokeStyle = iceColor(0.65, 0.22 * arcFade, arc.tint);
        ctx.beginPath();
        ctx.moveTo(arc.p0.x, arc.p0.y);
        ctx.bezierCurveTo(arc.p1.x, arc.p1.y, arc.p2.x, arc.p2.y, arc.p3.x, arc.p3.y);
        ctx.stroke();
      }
      ctx.restore();
    }

    // Terminal-glyph tree cells
    ctx.font = '12.5px "JetBrains Mono", "Cascadia Code", "Fira Code", ui-monospace, Consolas, monospace';
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';

    const SETTLE_CHARS = ['.', ':', '+', '*', '~'];
    for (const cell of this.cells) {
      const appear = clamp((bloomTime - cell.revealDelay) / 0.34, 0, 1);
      if (appear <= 0.01) continue;

      const sway = (!this.reducedMotion && cell.swayAmp)
        ? Math.sin(this.time * 0.85 + cell.phase) * cell.swayAmp
        : 0;
      const shimmer = (!this.reducedMotion && cell.prio === 1)
        ? 0.92 + Math.sin(this.time * 1.4 + cell.phase) * 0.08
        : 1;

      const ch = appear < 0.72
        ? SETTLE_CHARS[Math.floor((appear * 12 + cell.phase) % SETTLE_CHARS.length)]
        : cell.ch;

      ctx.fillStyle = iceColor(cell.tone, cell.alpha * appear * shimmer, cell.tint);
      ctx.fillText(ch, cell.x + sway, cell.y);
    }

    // Sparse falling leaves
    const leafFade = clamp((bloomTime - 0.9) / 0.6, 0, 1);
    if (leafFade > 0.01) {
      for (const leaf of this.leaves) {
        const edgeFade = leaf.y > -10 ? clamp(1 - (leaf.y + 10) / 26, 0, 1) : 1;
        ctx.fillStyle = `rgba(218, 236, 255, ${(0.40 * edgeFade * leafFade).toFixed(3)})`;
        ctx.fillText(leaf.ch, leaf.x, leaf.y);
      }

      // Tiny crossing insects
      if (!this.reducedMotion) {
        for (const ins of this.insects) {
          const t = this.time * ins.speed + ins.phase;
          const ix = ins.cx + Math.cos(t) * ins.rx;
          const iy = ins.cy + Math.sin(t * 2) * ins.ry;
          ctx.fillStyle = `rgba(238, 246, 255, ${(0.42 * leafFade).toFixed(3)})`;
          ctx.fillText(Math.sin(t * 8) > 0 ? '·' : ':', ix, iy);
        }
      }
    }

    // Subtle icy commit diamonds embedded along trunk & limbs
    for (const g of this.commitGems) {
      const a = clamp((bloomTime - g.delay) / 0.35, 0, 1);
      if (a <= 0.01) continue;
      ctx.fillStyle = `rgba(224, 240, 255, ${(0.72 * a).toFixed(3)})`;
      ctx.beginPath();
      ctx.moveTo(g.x, g.y - 3.2);
      ctx.lineTo(g.x + 3.2, g.y);
      ctx.lineTo(g.x, g.y + 3.2);
      ctx.lineTo(g.x - 3.2, g.y);
      ctx.closePath();
      ctx.fill();
    }

    // Single warm amber light for HEAD
    const headFade = clamp((bloomTime - 0.72) / 0.45, 0, 1);
    if (headFade > 0.01) {
      const pulse = this.reducedMotion ? 1 : 0.88 + Math.sin(this.time * 2.0) * 0.12;
      const hx = this.headNode.x;
      const hy = this.headNode.y;

      const glow = ctx.createRadialGradient(hx, hy, 1, hx, hy, 22 * pulse);
      glow.addColorStop(0, `rgba(234, 176, 103, ${(0.46 * headFade).toFixed(3)})`);
      glow.addColorStop(0.55, `rgba(234, 176, 103, ${(0.14 * headFade).toFixed(3)})`);
      glow.addColorStop(1, 'rgba(234, 176, 103, 0)');
      ctx.fillStyle = glow;
      ctx.beginPath();
      ctx.arc(hx, hy, 22 * pulse, 0, Math.PI * 2);
      ctx.fill();

      ctx.strokeStyle = `rgba(234, 176, 103, ${(0.68 * headFade).toFixed(3)})`;
      ctx.lineWidth = 1.2;
      ctx.beginPath();
      ctx.arc(hx, hy, 7.6, 0, Math.PI * 2);
      ctx.stroke();

      ctx.fillStyle = `rgba(234, 176, 103, ${headFade.toFixed(3)})`;
      ctx.beginPath();
      ctx.moveTo(hx, hy - 4.8);
      ctx.lineTo(hx + 4.8, hy);
      ctx.lineTo(hx, hy + 4.8);
      ctx.lineTo(hx - 4.8, hy);
      ctx.closePath();
      ctx.fill();
    }

    ctx.restore();
  }
}
