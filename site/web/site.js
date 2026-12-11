// TRend's website: loads the demos (TRend built for WebAssembly) and draws their cells.
//
// Each <canvas class="term" data-demo="N"> is one demo. The module only ever sees numbers: the
// page tells it its size in cells, the time, and the pointer and keys; it hands back four
// numbers a cell (character, text colour, background colour, attributes), which are drawn
// here. Block, quadrant, sextant, braille and box-drawing characters are drawn as shapes, so
// they line up exactly whatever font the visitor has.

const CELL_W = 9;   // CSS pixels: TRend's cells are twice as tall as wide.
const CELL_H = 18;
const DEFAULT = 0xff000000;
const PAGE_BG = [0, 0, 0];
const PAGE_FG = [228, 228, 228];
const FONT = '"VT323", "Share Tech Mono", "Cascadia Mono", "JetBrains Mono", Menlo, Consolas, "DejaVu Sans Mono", monospace';

// Every demo, and whether colours are shown as a 256-colour terminal would (the default) or in
// full. The choice is remembered in this browser when it can be.
const TERMINALS = [];
let INDEXED = true;
try {
  INDEXED = localStorage.getItem('trend-palette') !== 'full';
} catch (error) {
  INDEXED = true;
}

function setPalette(indexed) {
  INDEXED = indexed;
  try {
    localStorage.setItem('trend-palette', indexed ? '256' : 'full');
  } catch (error) {
    // Not remembered; it still applies now.
  }
  for (const terminal of TERMINALS) terminal.applyPalette();
}

const SPECIAL = {
  Enter: 1, Escape: 2, Tab: 3, Backspace: 4, ArrowLeft: 5, ArrowRight: 6, ArrowUp: 7,
  ArrowDown: 8, Home: 9, End: 10, PageUp: 11, PageDown: 12, Delete: 13,
};

// Quadrant characters: which of the four quarters (top left, top right, bottom left, bottom
// right) are ink.
const QUADRANTS = {
  0x2580: 0b0011, 0x2584: 0b1100, 0x2588: 0b1111, 0x258c: 0b0101, 0x2590: 0b1010,
  0x2596: 0b0100, 0x2597: 0b1000, 0x2598: 0b0001, 0x259d: 0b0010, 0x2599: 0b1101,
  0x259a: 0b1001, 0x259b: 0b0111, 0x259c: 0b1011, 0x259e: 0b0110, 0x259f: 0b1110,
};

// Box drawing: which arms go out from the middle (up, right, down, left), and how heavy.
const BOXES = {
  0x2500: [0, 1, 0, 1], 0x2502: [1, 0, 1, 0], 0x250c: [0, 1, 1, 0], 0x2510: [0, 0, 1, 1],
  0x2514: [1, 1, 0, 0], 0x2518: [1, 0, 0, 1], 0x251c: [1, 1, 1, 0], 0x2524: [1, 0, 1, 1],
  0x252c: [0, 1, 1, 1], 0x2534: [1, 1, 0, 1], 0x253c: [1, 1, 1, 1],
  0x2501: [0, 2, 0, 2], 0x2503: [2, 0, 2, 0],
};
const ROUNDED = { 0x256d: [0, 1, 1, 0], 0x256e: [0, 0, 1, 1], 0x256f: [1, 0, 0, 1], 0x2570: [1, 1, 0, 0] };

function rgb(value, fallback) {
  if (value === DEFAULT) return fallback;
  return [(value >> 16) & 255, (value >> 8) & 255, value & 255];
}

function css(c) {
  return `rgb(${c[0]},${c[1]},${c[2]})`;
}

class Terminal {
  constructor(module, canvas) {
    this.module = module;
    this.exports = module.instance.exports;
    this.canvas = canvas;
    this.context = canvas.getContext('2d', { alpha: false });
    this.kind = Number(canvas.dataset.demo);
    this.wheel = canvas.dataset.wheel === '1';
    // A background behind the whole page: no label, no pointer, as big as the window.
    this.backdrop = canvas.dataset.backdrop === '1';
    this.visible = false;
    this.handle = null;
    this.buttons = 0;
    this.last = null;
    if (!this.backdrop) this.frame();
    this.measure();
    this.handle = this.exports.site_new(this.kind, this.columns, this.rows);
    this.applyPalette();
    if (!this.backdrop) this.listen();
  }

  // Puts the canvas full width, under a line saying what it is, how big, and its colours.
  frame() {
    const live = document.createElement('div');
    live.className = 'live';
    if (this.canvas.dataset.bare === '1') live.classList.add('bare');
    const bar = document.createElement('div');
    bar.className = 'live-bar';
    const name = this.canvas.dataset.name || 'demo';
    bar.innerHTML = `<span class="name">Live // ${name}</span><span><span class="size"></span> // <button class="palette" type="button"></button></span>`;
    this.canvas.replaceWith(live);
    live.append(bar, this.canvas);
    this.sizeLabel = bar.querySelector('.size');
    this.paletteButton = bar.querySelector('button.palette');
    this.paletteButton.addEventListener('click', () => setPalette(!INDEXED));
  }

  // Shows the demo's colours as a 256-colour terminal would, or in full.
  applyPalette() {
    if (this.handle !== null) this.exports.site_palette(this.handle, INDEXED ? 1 : 0);
    if (!this.paletteButton) return;
    this.paletteButton.textContent = INDEXED ? '256 colours' : '24-bit colour';
    this.paletteButton.title = INDEXED
      ? 'Shown as a 256-colour terminal shows it. Click for full colour.'
      : 'Shown in full colour. Click for the 256-colour palette.';
  }

  // Columns from the canvas's width on the page; rows from data-rows (or its height).
  measure() {
    const box = this.canvas.getBoundingClientRect();
    const rows = Number(this.canvas.dataset.rows) || Math.floor(box.height / CELL_H);
    this.columns = Math.max(20, Math.floor(box.width / CELL_W));
    // On a narrow screen, fewer rows, so a demo is never much taller than it is wide.
    this.rows = this.backdrop
      ? Math.max(12, Math.ceil(window.innerHeight / CELL_H))
      : Math.max(12, Math.min(rows, Math.round(this.columns * 0.6)));
    const ratio = window.devicePixelRatio || 1;
    this.scale = ratio;
    this.canvas.style.height = `${this.rows * CELL_H}px`;
    this.canvas.width = Math.round(this.columns * CELL_W * ratio);
    this.canvas.height = Math.round(this.rows * CELL_H * ratio);
    this.offsetX = (box.width - this.columns * CELL_W) / 2;
    if (this.sizeLabel) this.sizeLabel.textContent = `${this.columns}×${this.rows} cells`;
    if (this.handle !== null) this.exports.site_resize(this.handle, this.columns, this.rows);
  }

  cellAt(event) {
    const box = this.canvas.getBoundingClientRect();
    const sx = (this.columns * CELL_W) / box.width;
    const x = Math.floor(((event.clientX - box.left) * sx) / CELL_W);
    const y = Math.floor((event.clientY - box.top) / CELL_H);
    return [Math.max(0, Math.min(this.columns - 1, x)), Math.max(0, Math.min(this.rows - 1, y))];
  }

  listen() {
    const canvas = this.canvas;
    const mouse = (action, button, event) => {
      const [x, y] = this.cellAt(event);
      this.exports.site_mouse(this.handle, action, button, x, y);
    };
    const which = (event) => ({ 0: 0, 1: 1, 2: 2 })[event.button] ?? 0;
    canvas.addEventListener('pointerdown', (event) => {
      canvas.focus({ preventScroll: true });
      canvas.setPointerCapture(event.pointerId);
      this.buttons |= 1 << event.button;
      mouse(1, which(event), event);
      event.preventDefault();
    });
    canvas.addEventListener('pointerup', (event) => {
      this.buttons &= ~(1 << event.button);
      mouse(2, which(event), event);
    });
    canvas.addEventListener('pointermove', (event) => {
      const [x, y] = this.cellAt(event);
      const key = `${x},${y}`;
      if (key === this.last) return;
      this.last = key;
      if (this.buttons) mouse(3, this.buttons & 1 ? 0 : this.buttons & 4 ? 2 : 1, event);
      else mouse(0, 0, event);
    });
    canvas.addEventListener('contextmenu', (event) => event.preventDefault());
    canvas.addEventListener('wheel', (event) => {
      if (!this.wheel && document.activeElement !== canvas) return;
      event.preventDefault();
      mouse(event.deltaY < 0 ? 4 : 5, 0, event);
    }, { passive: false });
    canvas.addEventListener('keydown', (event) => {
      const modifiers = (event.shiftKey ? 1 : 0) | (event.ctrlKey ? 2 : 0) | (event.altKey ? 4 : 0);
      if (event.key in SPECIAL) {
        // Tab leaves the demo unless something in it is being typed into; keep the page usable.
        if (event.key === 'Tab') return;
        this.exports.site_key(this.handle, 1, SPECIAL[event.key], modifiers);
        event.preventDefault();
      } else if ([...event.key].length === 1 && !event.metaKey) {
        this.exports.site_key(this.handle, 0, event.key.codePointAt(0), modifiers);
        event.preventDefault();
      }
    });
  }

  draw(seconds) {
    const exports = this.exports;
    const pointer = exports.site_frame(this.handle, seconds);
    const length = exports.site_cells_len(this.handle);
    if (!pointer || !length) return;
    const cells = new Uint32Array(exports.memory.buffer, pointer, length);
    const g = this.context;
    const s = this.scale;
    const w = CELL_W * s;
    const h = CELL_H * s;
    g.setTransform(1, 0, 0, 1, 0, 0);
    g.textBaseline = 'middle';
    g.textAlign = 'center';
    const font = `${Math.round(19 * s)}px ${FONT}`;
    const bold = `bold ${Math.round(19 * s)}px ${FONT}`;
    let current = '';
    for (let row = 0; row < this.rows; row++) {
      const y = Math.round(row * h);
      const y2 = Math.round((row + 1) * h);
      for (let column = 0; column < this.columns; column++) {
        const at = (row * this.columns + column) * 4;
        const glyph = cells[at];
        const fg = rgb(cells[at + 1], PAGE_FG);
        const bg = rgb(cells[at + 2], PAGE_BG);
        const x = Math.round(column * w);
        const x2 = Math.round((column + 1) * w);
        const cw = x2 - x;
        const ch = y2 - y;
        g.fillStyle = css(bg);
        g.fillRect(x, y, cw, ch);
        if (glyph === 32 || glyph === 0) continue;
        g.fillStyle = css(fg);
        if (glyph in QUADRANTS) {
          const m = QUADRANTS[glyph];
          const mx = Math.round(x + cw / 2);
          const my = Math.round(y + ch / 2);
          if (m & 1) g.fillRect(x, y, mx - x, my - y);
          if (m & 2) g.fillRect(mx, y, x2 - mx, my - y);
          if (m & 4) g.fillRect(x, my, mx - x, y2 - my);
          if (m & 8) g.fillRect(mx, my, x2 - mx, y2 - my);
        } else if (glyph >= 0x1fb00 && glyph <= 0x1fb3b) {
          // Sextants: six cells, two across and three down, skipping the two that are
          // already half blocks.
          let m = glyph - 0x1fb00 + 1;
          m += (m >= 21 ? 1 : 0) + (m >= 41 ? 1 : 0);
          const xs = [x, Math.round(x + cw / 2), x2];
          const ys = [y, Math.round(y + ch / 3), Math.round(y + (2 * ch) / 3), y2];
          for (let k = 0; k < 6; k++) {
            if (m & (1 << k)) {
              g.fillRect(xs[k % 2], ys[k >> 1], xs[(k % 2) + 1] - xs[k % 2], ys[(k >> 1) + 1] - ys[k >> 1]);
            }
          }
        } else if (glyph >= 0x2800 && glyph <= 0x28ff) {
          const m = glyph - 0x2800;
          const dots = [[0, 0], [0, 1], [0, 2], [1, 0], [1, 1], [1, 2], [0, 3], [1, 3]];
          const r = Math.max(1, cw * 0.16);
          for (let k = 0; k < 8; k++) {
            if (m & (1 << k)) {
              const cx = x + cw * (0.3 + 0.4 * dots[k][0]);
              const cy = y + ch * (0.14 + 0.24 * dots[k][1]);
              g.fillRect(cx - r, cy - r, 2 * r, 2 * r);
            }
          }
        } else if (glyph >= 0x2591 && glyph <= 0x2593) {
          const a = (glyph - 0x2590) / 4;
          g.fillStyle = css(bg.map((c, i) => Math.round(c + (fg[i] - c) * a)));
          g.fillRect(x, y, cw, ch);
        } else if (glyph >= 0x2581 && glyph <= 0x2587) {
          // Lower eighths.
          const part = Math.round((ch * (glyph - 0x2580)) / 8);
          g.fillRect(x, y2 - part, cw, part);
        } else if (glyph === 0x2594) {
          g.fillRect(x, y, cw, Math.max(1, Math.round(ch / 8)));
        } else if (glyph === 0x258f || glyph === 0x2595) {
          const thin = Math.max(1, Math.round(cw / 8));
          g.fillRect(glyph === 0x258f ? x : x2 - thin, y, thin, ch);
        } else if (glyph in BOXES || glyph in ROUNDED) {
          const arms = BOXES[glyph] || ROUNDED[glyph];
          const heavy = arms.includes(2);
          const t = Math.max(1, Math.round(s * (heavy ? 2 : 1)));
          const mx = Math.round(x + cw / 2 - t / 2);
          const my = Math.round(y + ch / 2 - t / 2);
          if (arms[0]) g.fillRect(mx, y, t, my - y + t);
          if (arms[2]) g.fillRect(mx, my, t, y2 - my);
          if (arms[1]) g.fillRect(mx, my, x2 - mx, t);
          if (arms[3]) g.fillRect(x, my, mx - x + t, t);
        } else {
          const want = cells[at + 3] & 1 ? bold : font;
          if (want !== current) {
            g.font = want;
            current = want;
          }
          g.fillText(String.fromCodePoint(glyph), x + cw / 2, y + ch / 2 + s);
        }
      }
    }
  }
}

async function start() {
  const canvases = [...document.querySelectorAll('canvas.term')];
  if (!canvases.length) return;
  let module;
  try {
    const response = await fetch('trend_site.wasm');
    if (!response.ok) throw new Error(`${response.status} ${response.statusText}`);
    module = await WebAssembly.instantiate(await response.arrayBuffer(), {});
  } catch (error) {
    for (const canvas of canvases) canvas.closest('.demo')?.classList.add('failed');
    console.error('TRend demos could not start', error);
    return;
  }
  document.documentElement.classList.add('live-page');
  const terminals = canvases.map((canvas) => new Terminal(module, canvas));
  TERMINALS.push(...terminals);
  const watcher = new IntersectionObserver((entries) => {
    for (const entry of entries) {
      const terminal = terminals.find((t) => t.canvas === entry.target);
      if (terminal) terminal.visible = entry.isIntersecting;
    }
  });
  for (const terminal of terminals) watcher.observe(terminal.canvas);
  let resizing = null;
  window.addEventListener('resize', () => {
    clearTimeout(resizing);
    resizing = setTimeout(() => terminals.forEach((t) => t.measure()), 120);
  });
  const started = performance.now();
  const still = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  const frame = (now) => {
    const seconds = (now - started) / 1000;
    for (const terminal of terminals) {
      if (terminal.visible) terminal.draw(still ? Math.min(seconds, 3) : seconds);
    }
    requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
}

// Headings that tear now and then (the copies are drawn by CSS from data-text).
for (const heading of document.querySelectorAll('main h2')) {
  heading.classList.add('glitch');
  heading.dataset.text = heading.textContent;
}

// The background can be turned off; the choice is remembered in this browser when it can be.
const backdropSwitch = document.querySelector('button.backdrop-switch');
function showBackdrop(on) {
  document.documentElement.classList.toggle('no-backdrop', !on);
  if (backdropSwitch) backdropSwitch.textContent = `Background: ${on ? 'skulls' : 'off'}`;
}
let backdropOn = true;
try {
  backdropOn = localStorage.getItem('trend-backdrop') !== 'off';
} catch (error) {
  backdropOn = true;
}
showBackdrop(backdropOn);
backdropSwitch?.addEventListener('click', () => {
  backdropOn = !backdropOn;
  showBackdrop(backdropOn);
  try {
    localStorage.setItem('trend-backdrop', backdropOn ? 'on' : 'off');
  } catch (error) {
    // Not remembered; it still applies now.
  }
});

// Copy buttons on the code blocks.
for (const button of document.querySelectorAll('button.copy')) {
  button.addEventListener('click', async () => {
    const code = button.closest('.code')?.querySelector('code')?.innerText ?? '';
    try {
      await navigator.clipboard.writeText(code);
      button.textContent = 'Copied';
      setTimeout(() => (button.textContent = 'Copy'), 1500);
    } catch {
      button.textContent = 'Select and copy';
    }
  });
}

start();
