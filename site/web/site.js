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

// Every demo on the page.
const TERMINALS = [];
// The colour modes a console offers, by the number TRend takes: full, 256, 16, none.
const COLOURS = ['24-bit', '256', '16', 'Mono'];
// A console's quality: how big its cells are next to the usual size. Smaller cells are more
// of them, for finer detail.
const QUALITIES = [['Low', 1.5], ['Med', 1], ['High', 2 / 3]];
const STILL = window.matchMedia('(prefers-reduced-motion: reduce)').matches;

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

// One cell's character, drawn in the box from (x, y) to (x2, y2). `ink(part)` gives the colour
// to draw with: the ink itself for 1, or that share of the way from the paper to the ink, for
// the shade characters. Blocks, quadrants, sextants, Braille and box lines are drawn as shapes,
// so they line up in any font; everything else is written in the font.
function drawShape(g, glyph, bold, x, y, x2, y2, s, pixels, fonts, ink) {
  const cw = x2 - x;
  const ch = y2 - y;
  g.fillStyle = ink(1);
  if (glyph in QUADRANTS) {
    const m = QUADRANTS[glyph];
    const mx = Math.round(x + cw / 2);
    const my = Math.round(y + ch / 2);
    if (m & 1) g.fillRect(x, y, mx - x, my - y);
    if (m & 2) g.fillRect(mx, y, x2 - mx, my - y);
    if (m & 4) g.fillRect(x, my, mx - x, y2 - my);
    if (m & 8) g.fillRect(mx, my, x2 - mx, y2 - my);
  } else if (glyph >= 0x1fb00 && glyph <= 0x1fb3b) {
    // Sextants: six cells, two across and three down, skipping the two that are already
    // half blocks.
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
      if (pixels && m & (1 << k)) {
        const px = Math.round(x + (cw * dots[k][0]) / 2);
        const py = Math.round(y + (ch * dots[k][1]) / 4);
        const px2 = Math.round(x + (cw * (dots[k][0] + 1)) / 2);
        const py2 = Math.round(y + (ch * (dots[k][1] + 1)) / 4);
        g.fillRect(px, py, px2 - px, py2 - py);
      } else if (m & (1 << k)) {
        const cx = x + cw * (0.3 + 0.4 * dots[k][0]);
        const cy = y + ch * (0.14 + 0.24 * dots[k][1]);
        g.fillRect(cx - r, cy - r, 2 * r, 2 * r);
      }
    }
  } else if (glyph >= 0x2591 && glyph <= 0x2593) {
    g.fillStyle = ink((glyph - 0x2590) / 4);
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
    const want = bold ? fonts.bold : fonts.normal;
    if (g.font !== want) g.font = want;
    g.textBaseline = 'middle';
    g.textAlign = 'center';
    g.fillText(String.fromCodePoint(glyph), x + cw / 2, y + ch / 2 + s);
  }
}

// Whether consoles draw their cells on the graphics card, as last chosen; the CPU otherwise.
const GPU_READY = typeof CellPainter !== 'undefined' && CellPainter.available();
let drawOnGpu = false;
try { drawOnGpu = GPU_READY && localStorage.getItem('trend-draw') === 'gpu'; } catch (error) { /* CPU */ }

class Terminal {
  constructor(module, canvas) {
    this.module = module;
    this.exports = module.instance.exports;
    this.canvas = canvas;
    // Braille drawn as a solid grid of two by four pixels, for the dithered scenes.
    this.pixels = canvas.dataset.pixels === '1';
    // Cells left the page's own colour are see-through, so the page shows behind them.
    this.clear = canvas.dataset.clear === '1';
    this.context = canvas.getContext('2d', { alpha: this.clear });
    this.kind = Number(canvas.dataset.demo);
    this.wheel = canvas.dataset.wheel === '1';
    // A console in the page boots like a terminal and takes input only once clicked. Others
    // (the top of the page, the footer) take the pointer as soon as it is over them.
    this.live = canvas.closest('.live');
    this.console = Boolean(this.live?.classList.contains('console'));
    this.active = !this.console;
    // Consoles start in 24-bit colour unless the page asks for another (data-start-colours:
    // 0 24-bit, 1 256, 2 16, 3 mono).
    this.colours = this.console ? Number(canvas.dataset.startColours ?? 0) : 1;
    this.zoom = 1;
    this.quality = 1;
    // Where a zoomed console looks, as a share of its width and height: it follows the pointer.
    this.lookX = 0.5;
    this.lookY = 0.5;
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
    if (this.console && drawOnGpu) this.useGpu(true);
  }

  // Takes the line above the canvas (made by wrap() when the page loaded) and wires up its
  // controls: colours, zoom and where to look.
  frame() {
    const bar = this.live?.querySelector('.live-bar');
    if (!bar) return;
    this.sizeLabel = bar.querySelector('.size');
    this.stateLabel = bar.querySelector('.state');
    for (const button of bar.querySelectorAll('[data-colours]')) {
      button.addEventListener('click', () => {
        this.colours = Number(button.dataset.colours);
        this.applyPalette();
      });
    }
    for (const button of bar.querySelectorAll('[data-zoom]')) {
      button.addEventListener('click', () => {
        this.zoom = Math.max(1, Math.min(4, this.zoom + Number(button.dataset.zoom)));
        this.showControls();
      });
    }
    for (const button of bar.querySelectorAll('[data-quality]')) {
      button.addEventListener('click', () => {
        this.quality = Number(button.dataset.quality);
        this.measure();
        this.showControls();
      });
    }
    // CPU or GPU, for every console at once, remembered for next time.
    this.timeLabel = bar.querySelector('.took');
    for (const button of bar.querySelectorAll('[data-draw]')) {
      if (button.dataset.draw === '1' && !GPU_READY) {
        button.disabled = true;
        button.title = 'This browser cannot draw with WebGL 2';
      }
      button.addEventListener('click', () => {
        drawOnGpu = button.dataset.draw === '1' && GPU_READY;
        try { localStorage.setItem('trend-draw', drawOnGpu ? 'gpu' : 'cpu'); } catch (error) { /* this visit only */ }
        for (const terminal of TERMINALS) if (terminal.console) terminal.useGpu(drawOnGpu);
      });
    }
    this.showControls();
  }

  // Marks the chosen colours, zoom and view in the line above.
  showControls() {
    if (!this.live) return;
    for (const button of this.live.querySelectorAll('[data-colours]')) {
      button.setAttribute('aria-pressed', String(Number(button.dataset.colours) === this.colours));
    }
    for (const button of this.live.querySelectorAll('[data-quality]')) {
      button.setAttribute('aria-pressed', String(Number(button.dataset.quality) === this.quality));
    }
    for (const button of this.live.querySelectorAll('[data-draw]')) {
      button.setAttribute('aria-pressed', String((button.dataset.draw === '1') === Boolean(this.gpu)));
    }
    const zoom = this.live.querySelector('.zoom');
    if (zoom) zoom.textContent = `${this.zoom}×`;
  }

  // The console's two fonts, for its cell size.
  fonts() {
    const size = Math.round(19 * this.scale * (this.ch / CELL_H));
    return { normal: `${size}px ${FONT}`, bold: `bold ${size}px ${FONT}` };
  }

  // Shows how long drawing a frame takes, twice a second, beside the size.
  timed(milliseconds) {
    this.drawTimes = (this.drawTimes ?? 0) + milliseconds;
    this.drawCount = (this.drawCount ?? 0) + 1;
    const now = performance.now();
    if (!this.timeLabel || now - (this.timedAt ?? 0) < 500) return;
    const mean = this.drawTimes / this.drawCount;
    this.timeLabel.textContent = `${this.gpu ? 'GPU' : 'CPU'} ${mean < 10 ? mean.toFixed(1) : Math.round(mean)} ms`;
    this.timedAt = now;
    this.drawTimes = 0;
    this.drawCount = 0;
  }

  // Draws on the graphics card (or back on the CPU). The card draws into a canvas of its own
  // laid over this one; the pointer still goes to this one, underneath.
  useGpu(on) {
    if (on && !this.painter) {
      try {
        const layer = document.createElement('canvas');
        layer.className = 'gpu-layer';
        layer.setAttribute('aria-hidden', 'true');
        this.canvas.after(layer);
        this.painter = new CellPainter(layer);
        this.layer = layer;
      } catch (error) {
        console.warn('GPU drawing is not available here; the CPU draws instead', error);
        this.layer?.remove();
        this.painter = null;
        this.layer = null;
        on = false;
      }
    }
    this.gpu = Boolean(on && this.painter);
    if (this.layer) this.layer.hidden = !this.gpu;
    if (this.gpu) this.context.clearRect(0, 0, this.canvas.width, this.canvas.height);
    this.drawTimes = 0;
    this.drawCount = 0;
    this.showControls();
  }

  drawGpu(cells) {
    const painter = this.painter;
    const layer = this.layer;
    if (layer.width !== this.canvas.width || layer.height !== this.canvas.height) {
      layer.width = this.canvas.width;
      layer.height = this.canvas.height;
    }
    layer.style.height = this.canvas.style.height;
    const s = this.scale;
    const w = this.cw * s;
    const h = this.ch * s;
    const view = this.window();
    painter.shapes(w, h);
    const fonts = this.fonts();
    const count = this.columns * this.rows;
    const data = painter.frame(count);
    for (let index = 0; index < count; index++) {
      const at = index * 4;
      const glyph = cells[at];
      const bold = cells[at + 3] & 1;
      let slot = 0;
      if (glyph !== 32 && glyph !== 0) {
        slot = painter.slot(glyph * 2 + bold, (pen, x, y, width, height) => drawShape(
          pen, glyph, bold, x, y, x + width, y + height, s, this.pixels, fonts,
          (part) => `rgba(255,255,255,${part})`,
        ));
      }
      data.slot[at] = slot & 255;
      data.slot[at + 1] = slot >> 8;
      const fg = rgb(cells[at + 1], PAGE_FG);
      const bg = rgb(cells[at + 2], PAGE_BG);
      data.ink[at] = fg[0]; data.ink[at + 1] = fg[1]; data.ink[at + 2] = fg[2]; data.ink[at + 3] = 255;
      data.paper[at] = bg[0]; data.paper[at + 1] = bg[1]; data.paper[at + 2] = bg[2];
      data.paper[at + 3] = this.clear && cells[at + 2] === DEFAULT ? 0 : 255;
    }
    painter.draw({
      columns: this.columns, rows: this.rows,
      cellWidth: w * this.zoom, cellHeight: h * this.zoom,
      originX: view.x, originY: view.y,
    });
  }

  // Shows the demo's colours as a terminal with that many would.
  applyPalette() {
    if (this.handle !== null) this.exports.site_palette(this.handle, this.colours);
    this.showControls();
  }

  // The part of the screen on show, in cells: all of it, or, zoomed in, the part the pointer
  // is over (its left edge shows the left side, and so on).
  window() {
    const width = this.columns / this.zoom;
    const height = this.rows / this.zoom;
    return {
      x: this.lookX * (this.columns - width),
      y: this.lookY * (this.rows - height),
      width,
      height,
    };
  }

  // The console boots: a short log types out over a black screen, which then wipes away to show
  // the demo running. It happens the first time the console is scrolled to.
  boot() {
    if (!this.console || this.booting || this.booted) return;
    this.booting = true;
    const log = this.live.querySelector('.boot');
    const name = this.canvas.dataset.name || 'demo';
    const lines = [
      ['trend.wasm', `demo/${name}`],
      ['surface', `${this.columns}×${this.rows} cells`],
      ['encoder', this.canvas.dataset.encoder || 'cells'],
      ['colours', COLOURS[this.colours]],
      ['input', 'pointer, wheel, keys'],
    ];
    const text = lines.map(([key, value]) => `${key.padEnd(11)}:: ${value}`).join('\n') + '\nboot ..................... ok';
    const finish = () => {
      log.classList.add('done');
      setTimeout(() => {
        log.hidden = true;
        this.booted = true;
        this.live.classList.add('booted');
      }, STILL ? 0 : 520);
    };
    if (STILL) {
      log.textContent = text;
      finish();
      return;
    }
    const started = performance.now();
    const type = (now) => {
      if (this.booted) return;
      const shown = Math.min(text.length, Math.floor((now - started) / 6));
      log.textContent = text.slice(0, shown) + (Math.floor(now / 260) % 2 ? '█' : ' ');
      if (shown < text.length) requestAnimationFrame(type);
      else setTimeout(finish, 260);
    };
    requestAnimationFrame(type);
  }

  // Takes the pointer and keys until something else on the page is clicked.
  activate() {
    if (this.active) return;
    if (!this.booted) {
      this.booted = true;
      const log = this.live.querySelector('.boot');
      if (log) log.hidden = true;
      this.live.classList.add('booted');
    }
    this.active = true;
    this.live.classList.add('active');
    if (this.stateLabel) this.stateLabel.textContent = 'Interactive // click outside to release';
    this.canvas.focus({ preventScroll: true });
  }

  release() {
    if (!this.console || !this.active) return;
    this.active = false;
    this.buttons = 0;
    this.live.classList.remove('active');
    if (this.stateLabel) this.stateLabel.textContent = 'Idle // click to interact';
  }

  // Columns from the canvas's width on the page; rows from data-rows (or its height).
  measure() {
    const box = this.canvas.getBoundingClientRect();
    // Put away (behind the ASCII studio), it has no size to measure; it is measured again
    // when it is back.
    if (!box.width) return;
    // The cells' size for the console's quality; the console stays the same size on the page.
    const size = QUALITIES[this.quality][1];
    this.cw = CELL_W * size;
    this.ch = CELL_H * size;
    const usual = Number(this.canvas.dataset.rows) || Math.floor(box.height / CELL_H);
    // On a narrow screen, fewer rows, so a demo is never much taller than it is wide.
    let height = Math.max(12, Math.min(usual, Math.round(Math.floor(box.width / CELL_W) * 0.6))) * CELL_H;
    // A console is closer to square than a strip, and never taller than most of the window.
    // A console can ask to be flatter (data-shape, height over width) and to take less of the
    // window (data-reach); on a phone every console is nearly square.
    if (this.console) {
      const shape = box.width < 700 ? 0.95 : Number(this.canvas.dataset.shape || 0.62);
      const reach = Number(this.canvas.dataset.reach || 0.8);
      height = Math.max(14 * CELL_H, Math.min(box.width * shape, window.innerHeight * reach));
    }
    this.columns = Math.max(10, Math.floor(box.width / this.cw));
    this.rows = this.backdrop
      ? Math.max(12, Math.ceil(window.innerHeight / this.ch))
      : Math.max(6, Math.round(height / this.ch));
    const ratio = window.devicePixelRatio || 1;
    this.scale = ratio;
    this.canvas.style.height = `${this.rows * this.ch}px`;
    this.canvas.width = Math.round(this.columns * this.cw * ratio);
    this.canvas.height = Math.round(this.rows * this.ch * ratio);
    this.offsetX = (box.width - this.columns * this.cw) / 2;
    if (this.sizeLabel) this.sizeLabel.textContent = `${this.columns}×${this.rows} cells`;
    if (this.handle !== null) this.exports.site_resize(this.handle, this.columns, this.rows);
  }

  cellAt(event) {
    const box = this.canvas.getBoundingClientRect();
    const view = this.window();
    const x = Math.floor(view.x + ((event.clientX - box.left) / box.width) * view.width);
    const y = Math.floor(view.y + ((event.clientY - box.top) / box.height) * view.height);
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
      // A console's first click wakes it rather than reaching the demo.
      if (!this.active) {
        this.activate();
        event.preventDefault();
        return;
      }
      canvas.focus({ preventScroll: true });
      canvas.setPointerCapture(event.pointerId);
      this.buttons |= 1 << event.button;
      mouse(1, which(event), event);
      event.preventDefault();
    });
    canvas.addEventListener('pointerup', (event) => {
      if (!this.active) return;
      this.buttons &= ~(1 << event.button);
      mouse(2, which(event), event);
    });
    canvas.addEventListener('pointermove', (event) => {
      // Zoomed in, the view follows the pointer, whether or not the console has been clicked.
      if (this.zoom > 1) {
        const box = canvas.getBoundingClientRect();
        this.lookX = Math.max(0, Math.min(1, (event.clientX - box.left) / box.width));
        this.lookY = Math.max(0, Math.min(1, (event.clientY - box.top) / box.height));
      }
      if (!this.active) return;
      const [x, y] = this.cellAt(event);
      const key = `${x},${y}`;
      if (key === this.last) return;
      this.last = key;
      if (this.buttons) mouse(3, this.buttons & 1 ? 0 : this.buttons & 4 ? 2 : 1, event);
      else mouse(0, 0, event);
    });
    canvas.addEventListener('contextmenu', (event) => event.preventDefault());
    canvas.addEventListener('wheel', (event) => {
      if (!this.active || (!this.wheel && !this.console && document.activeElement !== canvas)) return;
      event.preventDefault();
      mouse(event.deltaY < 0 ? 4 : 5, 0, event);
    }, { passive: false });
    canvas.addEventListener('keydown', (event) => {
      if (!this.active) return;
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
    if (this.started === undefined) this.started = performance.now();
    const exports = this.exports;
    const pointer = exports.site_frame(this.handle, seconds);
    const length = exports.site_cells_len(this.handle);
    if (!pointer || !length) return;
    const cells = new Uint32Array(exports.memory.buffer, pointer, length);
    // A see-through screen with nothing on it is cleared once, then left alone.
    if (this.clear) {
      let empty = true;
      for (let at = 0; at < length; at += 4) {
        if ((cells[at] !== 32 && cells[at] !== 0) || cells[at + 2] !== DEFAULT) {
          empty = false;
          break;
        }
      }
      if (empty) {
        if (!this.wasEmpty) this.context.clearRect(0, 0, this.canvas.width, this.canvas.height);
        this.wasEmpty = true;
        return;
      }
      this.wasEmpty = false;
    }
    const began = performance.now();
    if (this.gpu) {
      this.drawGpu(cells);
      this.timed(performance.now() - began);
      return;
    }
    const g = this.context;
    const s = this.scale;
    const w = this.cw * s;
    const h = this.ch * s;
    // Zoomed in, only part of the screen is drawn, larger.
    const view = this.window();
    g.setTransform(this.zoom, 0, 0, this.zoom, -this.zoom * view.x * w, -this.zoom * view.y * h);
    const firstRow = Math.max(0, Math.floor(view.y));
    const lastRow = Math.min(this.rows, Math.ceil(view.y + view.height));
    const firstColumn = Math.max(0, Math.floor(view.x));
    const lastColumn = Math.min(this.columns, Math.ceil(view.x + view.width));
    const fonts = this.fonts();
    for (let row = firstRow; row < lastRow; row++) {
      const y = Math.round(row * h);
      const y2 = Math.round((row + 1) * h);
      for (let column = firstColumn; column < lastColumn; column++) {
        const at = (row * this.columns + column) * 4;
        const glyph = cells[at];
        const fg = rgb(cells[at + 1], PAGE_FG);
        const bg = rgb(cells[at + 2], PAGE_BG);
        const x = Math.round(column * w);
        const x2 = Math.round((column + 1) * w);
        const cw = x2 - x;
        const ch = y2 - y;
        if (this.clear && cells[at + 2] === DEFAULT) {
          g.clearRect(x, y, cw, ch);
        } else {
          g.fillStyle = css(bg);
          g.fillRect(x, y, cw, ch);
        }
        if (glyph === 32 || glyph === 0) continue;
        drawShape(g, glyph, cells[at + 3] & 1, x, y, x2, y2, s, this.pixels, fonts,
          (part) => (part === 1 ? css(fg) : css(bg.map((c, k) => Math.round(c + (fg[k] - c) * part)))));
      }
    }
    this.timed(performance.now() - began);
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
    endIntro();
    gate?.remove();
    return;
  }
  document.documentElement.classList.add('live-page');
  const terminals = canvases.map((canvas) => new Terminal(module, canvas));
  TERMINALS.push(...terminals);
  // Consoles boot the first time they are scrolled to, and let go when the page is clicked
  // elsewhere.
  const booter = new IntersectionObserver((entries) => {
    for (const entry of entries) {
      if (!entry.isIntersecting) continue;
      const terminal = terminals.find((t) => t.live === entry.target);
      if (terminal) setTimeout(() => terminal.boot(), STILL ? 0 : 350);
      booter.unobserve(entry.target);
    }
  }, { threshold: 0.35 });
  for (const terminal of terminals) if (terminal.console) booter.observe(terminal.live);
  document.addEventListener('pointerdown', (event) => {
    for (const terminal of terminals) {
      if (terminal.active && terminal.console && !terminal.live.contains(event.target)) terminal.release();
    }
  });
  const intro = terminals.find((t) => t.canvas.classList.contains('intro'));
  const hero = terminals.find((t) => t.canvas.closest('.hero'));
  if (intro && introCanvas && introCanvas.isConnected) {
    intro.canvas.style.background = 'transparent';
    // Tell the intro where the skull at the top of the page sits, in the intro's own cells, so
    // its skull glides there; and tell the top that the skull is handed over, not decoded.
    if (hero) {
      const place = module.instance.exports.site_hero_skull(hero.columns, hero.rows);
      const [left, top, tall] = [place & 255, (place >> 8) & 255, (place >> 16) & 255];
      const box = hero.canvas.getBoundingClientRect();
      const across = window.innerWidth / intro.columns;
      const x = Math.round((box.left + (left * box.width) / hero.columns) / across);
      const y = Math.round((box.top + top * CELL_H) / CELL_H);
      module.instance.exports.site_signal(intro.handle, 1, x, y, tall, 0);
      module.instance.exports.site_signal(hero.handle, 2, 0, 0, 0, 0);
    }
  }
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
  let count = 0;
  const frame = (now) => {
    const seconds = (now - started) / 1000;
    count += 1;
    for (const terminal of terminals) {
      if (!terminal.visible || terminal.gone) continue;
      // The background moves slowly: every other frame is plenty, and saves the work.
      if (terminal.canvas.classList.contains('backdrop') && count % 2 === 1) continue;
      // The top of the page holds still under the intro, and starts its own clock when the
      // intro has gone, so its skull, name and prompt arrive where they can be seen.
      let own = seconds;
      // The intro starts its clock when it starts: after the click that lets sound play.
      if (terminal.canvas === introCanvas) {
        if (document.documentElement.classList.contains('intro-gated')) continue;
        terminal.origin ??= now;
        own = (now - terminal.origin) / 1000;
      } else if (terminal.canvas.dataset.afterIntro === '1') {
        if (document.documentElement.classList.contains('intro-playing')) continue;
        terminal.origin ??= now;
        own = (now - terminal.origin) / 1000;
      }
      terminal.draw(still ? Math.min(own, 3) : own);
    }
    requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
  return module.instance.exports;
}

// Puts each demo full width, under a line saying what it is, how big, and its colours. This is
// done as soon as the page loads, before TRend itself has loaded, so the page's layout and the
// way things come in as they are scrolled to are settled from the start.
function wrap(canvas) {
  const live = document.createElement('div');
  live.className = 'live';
  if (canvas.dataset.bare === '1') live.classList.add('bare');
  const console = Boolean(canvas.closest('main section:not(.hero)'));
  const bar = document.createElement('div');
  bar.className = 'live-bar';
  const name = canvas.dataset.name || 'demo';
  if (console) {
    live.classList.add('console');
    const buttons = (items, key) =>
      items.map((label, i) => `<button type="button" data-${key}="${i}" aria-pressed="false">${label}</button>`).join('');
    bar.innerHTML = `<span class="name">Live // ${name}</span><span class="state">Idle // click to interact</span>`
      + '<span class="controls"><span class="size"></span>'
      + `<span class="group"><span class="label">Colour</span>${buttons(COLOURS, 'colours')}</span>`
      + '<span class="group"><span class="label">Zoom</span><button type="button" data-zoom="-1" aria-label="Zoom out">−</button>'
      + '<span class="zoom">1×</span><button type="button" data-zoom="1" aria-label="Zoom in">+</button></span>'
      + `<span class="group"><span class="label">Quality</span>${buttons(QUALITIES.map(([label]) => label), 'quality')}</span>`
      + `<span class="group draw"><span class="label">Draw</span>${buttons(['CPU', 'GPU'], 'draw')}<span class="took"></span></span></span>`;
  } else {
    bar.innerHTML = `<span class="name">Live // ${name}</span><span class="size"></span>`;
  }
  const screen = document.createElement('div');
  screen.className = 'screen';
  canvas.replaceWith(live);
  screen.append(canvas);
  if (console) {
    const log = document.createElement('pre');
    log.className = 'boot';
    log.setAttribute('aria-hidden', 'true');
    const hint = document.createElement('div');
    hint.className = 'hint';
    hint.textContent = '[ Click to interact ]';
    screen.append(log, hint);
  }
  live.append(bar, screen);
}
for (const canvas of document.querySelectorAll('canvas.term:not([data-backdrop])')) wrap(canvas);

// Sound: a long glitch under the intro, slowing from full speed to 75% near its end, fading
// into Beach Awakening, which slows from 75% to 45% over its first ten seconds and stays there,
// with short slices of the glitch and a stutter in the song now and then. Browsers play sound
// only after a click or key, so with sound on the intro waits for one. The choice is
// remembered in this browser when it can be.
// A data-bending glitch, made from scratch: back-to-back blocks of crushed random-byte noise,
// tiny stuck loops (which ring with harmonics), low crushed buzz and short dropouts, cut hard
// against each other so every join clicks, with the two channels mostly independent. The same
// seed always gives the same sound.
// The soundtrack is one baked file (site/web/audio/soundtrack.mp3), made at its final speed so
// the page plays it as it is: the glitch under the intro slowing to 75%, Beach Awakening fading in
// and slowing to 45%, a scatter of glitch hits, then the whole song at 45% with glitch hits mixed
// in, which loops. Times are in seconds; `hits` are where the glitches are (the sprites borrow them).
const SOUNDTRACK = {
  loopStart: 13.4, loopEnd: 333.6778, firstLoud: 574,
  hits: [4.6, 4.852, 5.663, 6.498, 7.214, 7.877, 8.807, 40.763, 52.648, 64.17, 83.685, 96.81, 108.25, 128.024, 142.836, 157.748, 173.266, 184.908, 204.116, 204.372, 219.683, 235.572, 254.057, 265.541, 265.8, 274.758, 290.28, 308.805, 318.591],
};
// Everything the page plays goes through one master volume, at 40% of full.
const SOUND_VOLUME = 0.4;
const Sound = {
  context: null,
  master: null,
  buffers: {},
  loading: Promise.resolve(),
  on: true,
  started: false,
  // How far the decoded file is shifted from the baked one (some decoders keep a little
  // silence at the start of an MP3); found once it is decoded.
  shift: 0,
  init() {
    try {
      this.on = localStorage.getItem('trend-sound') !== 'off';
    } catch (error) {
      this.on = true;
    }
    const Context = window.AudioContext || window.webkitAudioContext;
    if (!Context) {
      this.on = false;
      return;
    }
    this.context = new Context();
    this.master = this.context.createGain();
    this.master.gain.value = this.on ? SOUND_VOLUME : 0;
    this.master.connect(this.context.destination);
    this.loading = (async () => {
      const bytes = await (await fetch('audio/soundtrack.mp3')).arrayBuffer();
      const buffer = await new Promise((done, fail) => this.context.decodeAudioData(bytes, done, fail));
      const data = buffer.getChannelData(0);
      const limit = Math.min(data.length, buffer.sampleRate);
      let loud = 0;
      while (loud < limit && Math.abs(data[loud]) <= 0.01) loud += 1;
      const expected = (SOUNDTRACK.firstLoud / 44100) * buffer.sampleRate;
      this.shift = Math.max(0, (loud - expected) / buffer.sampleRate);
      this.buffers.music = buffer;
    })().catch((error) => console.warn('The sound could not be loaded', error));
  },
  // One source for the whole soundtrack, from `offset` (seconds) at `at` (audio clock).
  play(at, offset) {
    const source = this.context.createBufferSource();
    source.buffer = this.buffers.music;
    source.loop = true;
    source.loopStart = SOUNDTRACK.loopStart + this.shift;
    source.loopEnd = SOUNDTRACK.loopEnd + this.shift;
    const gain = this.context.createGain();
    // The live stutters chop this one and bend the song's pitch (detune).
    const chop = this.context.createGain();
    source.connect(gain).connect(chop).connect(this.master);
    source.start(at, offset + this.shift);
    this.song = source;
    this.songGain = chop;
    this.started = true;
    // Now and then, on top of the baked glitches, the song stutters or dips in pitch.
    const later = () => {
      this.bend();
      setTimeout(later, 9000 + Math.random() * 16000);
    };
    setTimeout(later, 20000 + Math.random() * 8000);
    return gain;
  },
  // Under the intro, `length` seconds long, then the music (all baked into one file).
  async intro(length) {
    if (!this.context) return;
    this.context.resume();
    await this.loading;
    if (!this.buffers.music || this.started) return;
    const now = this.context.currentTime;
    const gain = this.play(now, 0);
    // The glitch rises in rather than starting at full level: slowly at first, then faster.
    gain.gain.setValueAtTime(0, now);
    gain.gain.linearRampToValueAtTime(0.12, now + 0.6);
    gain.gain.linearRampToValueAtTime(0.7, now + 1.5);
  },
  // The music on its own (sound turned on after the intro): the loop, fading in.
  music() {
    if (this.started || !this.buffers.music) return;
    const now = this.context.currentTime;
    const gain = this.play(now, SOUNDTRACK.loopStart);
    gain.gain.setValueAtTime(0, now);
    gain.gain.linearRampToValueAtTime(0.7, now + 1.6);
  },
  // A stutter or a tape dip in the song.
  bend() {
    if (!this.context || !this.song || !this.on || this.context.state !== 'running') return;
    const now = this.context.currentTime;
    const length = 0.15 + Math.random() * 0.5;
    if (Math.random() < 0.5) {
      const bend = this.song.detune;
      bend.cancelScheduledValues(now);
      bend.setValueAtTime(0, now);
      bend.linearRampToValueAtTime(-700, now + length * 0.6);
      bend.linearRampToValueAtTime(0, now + length + 0.15);
    } else {
      const volume = this.songGain.gain;
      volume.cancelScheduledValues(now);
      let time = now;
      for (let i = 0; i < 6; i++) {
        volume.setValueAtTime(i % 2 ? 1 : 0.08, time);
        time += length / 6;
      }
      volume.setValueAtTime(1, time);
    }
    document.documentElement.classList.add('glitching');
    setTimeout(() => document.documentElement.classList.remove('glitching'), 240);
  },
  // A short blip borrowed from one of the soundtrack's baked glitches (for the sprites).
  blip(level = 0.22) {
    const music = this.buffers.music;
    if (!this.context || !music || !this.on || this.context.state !== 'running') return;
    const at = SOUNDTRACK.hits[Math.floor(Math.random() * SOUNDTRACK.hits.length)];
    const source = this.context.createBufferSource();
    source.buffer = music;
    source.playbackRate.value = 0.8 + Math.random() * 0.5;
    const gain = this.context.createGain();
    gain.gain.value = level / 0.7;
    let out = source.connect(gain);
    if (this.context.createStereoPanner) {
      const pan = this.context.createStereoPanner();
      pan.pan.value = Math.random() * 1.6 - 0.8;
      out = out.connect(pan);
    }
    out.connect(this.master);
    source.start(this.context.currentTime, at + this.shift, 0.1 + Math.random() * 0.14);
  },
  // Turns the sound on or off. Turning it on also starts the music if it has not started.
  async set(on) {
    this.on = on;
    try {
      localStorage.setItem('trend-sound', on ? 'on' : 'off');
    } catch (error) {
      // Not remembered; it still applies now.
    }
    showSound();
    if (!this.context) return;
    this.master.gain.setTargetAtTime(on ? SOUND_VOLUME : 0, this.context.currentTime, 0.05);
    if (on) {
      this.context.resume();
      await this.loading;
      this.music();
    }
  },
};
Sound.init();
const soundSwitch = document.querySelector('button.sound');
function showSound() {
  if (soundSwitch) soundSwitch.textContent = `Sound: ${Sound.on ? 'on' : 'off'}`;
}
showSound();
soundSwitch?.addEventListener('click', () => Sound.set(!Sound.on));

// The intro: TRend's own boot sequence over the page, which dissolves to show it. It plays
// every time the page opens, but not for people who prefer less motion. With sound on it waits
// for a click or key first (that is what lets the browser play sound); after that a click, key
// or scroll skips it.
const INTRO_LENGTH = 3.8;
const introCanvas = document.querySelector('canvas.term.intro');
const gate = document.querySelector('.gate');
function endIntro() {
  if (!introCanvas || !introCanvas.isConnected) return;
  const terminal = TERMINALS.find((t) => t.canvas === introCanvas);
  if (terminal) terminal.gone = true;
  // The top's skull is drawn before the intro goes, so the hand-over has no gap.
  const hero = TERMINALS.find((t) => t.canvas.closest('.hero'));
  if (hero && hero.handle !== null) {
    hero.origin = performance.now();
    hero.draw(0);
  }
  introCanvas.remove();
  gate?.remove();
  document.documentElement.classList.remove('intro-playing', 'intro-gated');
  revealVisible();
}
function runIntro() {
  document.documentElement.classList.remove('intro-gated');
  gate?.remove();
  setTimeout(() => {
    for (const kind of ['pointerdown', 'keydown', 'wheel', 'touchstart']) {
      window.addEventListener(kind, endIntro, { once: true, passive: true });
    }
  }, 300);
  // Give up waiting for the intro if it has not finished well after it should have.
  setTimeout(endIntro, (INTRO_LENGTH + 5) * 1000);
  const watch = () => {
    const terminal = TERMINALS.find((t) => t.canvas === introCanvas);
    if (terminal && terminal.started !== undefined && performance.now() - terminal.started > INTRO_LENGTH * 1000 + 50) {
      endIntro();
    } else if (introCanvas.isConnected) {
      requestAnimationFrame(watch);
    }
  };
  requestAnimationFrame(watch);
}
if (introCanvas) {
  if (STILL) {
    introCanvas.remove();
    gate?.remove();
  } else {
    document.documentElement.classList.add('intro-playing');
    if (Sound.on && Sound.context && gate) {
      document.documentElement.classList.add('intro-gated');
      const open = (event) => {
        if (event.type === 'keydown' && ['Tab', 'Shift', 'Control', 'Alt', 'Meta'].includes(event.key)) return;
        window.removeEventListener('pointerdown', open);
        window.removeEventListener('keydown', open);
        Sound.intro(INTRO_LENGTH);
        runIntro();
      };
      window.addEventListener('pointerdown', open);
      window.addEventListener('keydown', open);
    } else {
      gate?.remove();
      runIntro();
    }
  }
} else {
  gate?.remove();
}

// Things come in as they are scrolled to: headings decode out of random characters, and
// text, pictures and demos wipe in, a step at a time. Nothing is hidden without JavaScript, or
// for people who prefer less motion.
const NOISE = '!<>-_\\/[]{}=+*^?#%&$@01';
const revealing = window.matchMedia('(prefers-reduced-motion: reduce)').matches
  ? []
  : [...document.querySelectorAll(
      '.hero-text > *, .features article, main section .copy > *, main section:not(.hero) .live, .code, .apps > :not(.cards), .cards article, .start > *, footer > *',
    )];
function scramble(element) {
  const text = element.dataset.text || element.textContent;
  const started = performance.now();
  const step = (now) => {
    const done = Math.min(1, (now - started) / 650);
    const fixed = Math.floor(text.length * done);
    element.textContent = text.slice(0, fixed) + [...text.slice(fixed)]
      .map((c) => (c === ' ' ? ' ' : NOISE[Math.floor(Math.random() * NOISE.length)]))
      .join('');
    if (done < 1) requestAnimationFrame(step);
    else element.textContent = text;
  };
  requestAnimationFrame(step);
}
function reveal(element) {
  if (element.classList.contains('in')) return;
  element.classList.add('in');
  for (const heading of element.matches('h2, h3, .tag') ? [element] : element.querySelectorAll('h3')) {
    scramble(heading);
  }
}
const revealer = new IntersectionObserver(
  (entries) => {
    if (document.documentElement.classList.contains('intro-playing')) return;
    let order = 0;
    for (const entry of entries) {
      if (!entry.isIntersecting) continue;
      entry.target.style.animationDelay = `${order++ * 70}ms`;
      reveal(entry.target);
      revealer.unobserve(entry.target);
    }
  },
  { rootMargin: '0px 0px -8% 0px', threshold: 0.12 },
);
for (const element of revealing) {
  element.classList.add('reveal');
  revealer.observe(element);
}
// The last lines of the page can sit in the bottom margin the observer ignores, so reaching the
// end of the page shows whatever is left.
addEventListener('scroll', () => {
  if (document.documentElement.classList.contains('intro-playing')) return;
  if (innerHeight + scrollY < document.documentElement.scrollHeight - 4) return;
  let order = 0;
  for (const element of revealing) {
    if (element.classList.contains('in')) continue;
    element.style.animationDelay = `${order++ * 70}ms`;
    reveal(element);
    revealer.unobserve(element);
  }
}, { passive: true });
// Shows what is already on screen once the intro has gone.
function revealVisible() {
  let order = 0;
  for (const element of revealing) {
    if (element.classList.contains('in')) continue;
    const box = element.getBoundingClientRect();
    if (box.top < window.innerHeight * 0.92 && box.bottom > 0) {
      element.style.animationDelay = `${order++ * 70}ms`;
      reveal(element);
      revealer.unobserve(element);
    }
  }
}
if (!document.documentElement.classList.contains('intro-playing')) revealVisible();

// Little pixel-art things in the margins on wide screens, one or two beside each part of the
// page: turning cubes, eyes that follow the pointer and blink, beating hearts and spinning
// Greek letters. Each is drawn a pixel at a time, a few times a second, while it is on screen.
// They pixelate in as they are scrolled to, wiggle under the pointer, and burst into pixels when
// clicked (with a blip of the glitch), then put themselves back together.
const PIXEL = 5;
const INK = {
  white: [228, 228, 228], light: [178, 178, 178], grey: [128, 128, 128], dim: [78, 78, 78],
  dark: [44, 44, 44], black: [0, 0, 0], cyan: [95, 215, 255], pink: [255, 0, 95],
  rose: [255, 95, 135], deep: [135, 0, 47], orange: [255, 135, 0], yellow: [255, 215, 0],
  brown: [135, 63, 0],
};
const BAYER4 = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
const pointer = { x: -1e4, y: -1e4 };
addEventListener('pointermove', (event) => { pointer.x = event.clientX; pointer.y = event.clientY; }, { passive: true });

class Pixels {
  constructor(width, height) {
    this.width = width;
    this.height = height;
    this.image = new ImageData(width, height);
  }
  clear() { this.image.data.fill(0); }
  set(x, y, ink) {
    x = Math.round(x);
    y = Math.round(y);
    if (x < 0 || y < 0 || x >= this.width || y >= this.height) return;
    const i = (y * this.width + x) * 4;
    const d = this.image.data;
    [d[i], d[i + 1], d[i + 2]] = ink;
    d[i + 3] = 255;
  }
  // One of three inks by light, dithered between them (the hatched look of the background).
  shade(x, y, light, inks) {
    const level = Math.max(0, Math.min(0.999, light)) * (inks.length - 1);
    const low = Math.floor(level);
    const above = level - low > (BAYER4[(y & 3) * 4 + (x & 3)] + 0.5) / 16;
    this.set(x, y, inks[Math.min(inks.length - 1, low + (above ? 1 : 0))]);
  }
}

// A cube turning on two axes, its faces shaded by the light and dithered.
const CUBE_FACES = [
  [[0, 1, 3, 2], [-1, 0, 0]], [[4, 6, 7, 5], [1, 0, 0]], [[0, 4, 5, 1], [0, -1, 0]],
  [[2, 3, 7, 6], [0, 1, 0]], [[0, 2, 6, 4], [0, 0, -1]], [[1, 5, 7, 3], [0, 0, 1]],
];
function drawCube(px, t, sprite) {
  const n = px.width;
  const a = t * sprite.speed + sprite.phase;
  const b = t * sprite.speed * 0.63 + 0.7;
  const turn = ([x, y, z]) => {
    const x1 = x * Math.cos(a) + z * Math.sin(a);
    const z1 = -x * Math.sin(a) + z * Math.cos(a);
    return [x1, y * Math.cos(b) - z1 * Math.sin(b), y * Math.sin(b) + z1 * Math.cos(b)];
  };
  const corners = [];
  for (let i = 0; i < 8; i++) corners.push(turn([i & 4 ? 1 : -1, i & 2 ? 1 : -1, i & 1 ? 1 : -1]));
  const scale = n * 0.29;
  const flat = corners.map(([x, y]) => [n / 2 + x * scale - 0.5, n / 2 + y * scale - 0.5]);
  for (const [face, normal] of CUBE_FACES) {
    const [nx, ny, nz] = turn(normal);
    if (nz >= 0) continue;
    const light = 0.15 + 0.85 * Math.max(0, -nx * 0.35 - ny * 0.55 - nz * 0.75);
    const quad = face.map((k) => flat[k]);
    for (let y = 0; y < n; y++) for (let x = 0; x < n; x++) {
      let inside = true;
      for (let k = 0; k < 4 && inside; k++) {
        const [x0, y0] = quad[k];
        const [x1, y1] = quad[(k + 1) % 4];
        inside = (x1 - x0) * (y - y0) - (y1 - y0) * (x - x0) <= 0.35;
      }
      if (inside) px.shade(x, y, light, sprite.inks);
    }
  }
}

// An eye: the iris follows the pointer, and it blinks now and then.
function drawEye(px, t, sprite) {
  const w = px.width;
  const h = px.height;
  const cx = (w - 1) / 2;
  const cy = (h - 1) / 2;
  const box = sprite.canvas.getBoundingClientRect();
  const dx = pointer.x - (box.left + box.width / 2);
  const dy = pointer.y - (box.top + box.height / 2);
  const far = Math.hypot(dx, dy) || 1;
  const reach = Math.min(1, far / 260);
  const look = [(dx / far) * reach * w * 0.24, (dy / far) * reach * h * 0.2];
  sprite.look = sprite.look ? sprite.look.map((v, i) => v + (look[i] - v) * 0.35) : look;
  if (t > sprite.blinkAt + 0.22) sprite.blinkAt = t + 2 + Math.random() * 4.5;
  const blink = t > sprite.blinkAt ? Math.sin(((t - sprite.blinkAt) / 0.22) * Math.PI) : 0;
  const open = 1 - blink;
  const rx = w / 2 - 0.4;
  const ry = (h / 2 - 0.4) * Math.max(0.12, open);
  const ix = cx + sprite.look[0];
  const iy = cy + sprite.look[1];
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
    const e = ((x - cx) / rx) ** 2 + ((y - cy) / ry) ** 2;
    if (e > 1) continue;
    if (e > 0.62) { px.set(x, y, INK.dim); continue; }
    const d = Math.hypot(x - ix, (y - iy) * 1.05);
    if (d < h * 0.13) px.set(x, y, INK.black);
    else if (d < h * 0.3) px.shade(x, y, 0.95 - d / (h * 0.3) * 0.7, sprite.inks);
    else px.shade(x, y, 0.95 - Math.max(0, (y - cy) / h) * 0.9, [INK.grey, INK.light, INK.white]);
  }
  if (open > 0.5) px.set(ix - h * 0.12, iy - h * 0.12, INK.white);
}

// A heart that beats twice, then rests.
function drawHeart(px, t, sprite) {
  const n = px.width;
  const beat = (t * 1.1 + sprite.phase) % 1;
  const pulse = Math.max(0, Math.sin(beat * Math.PI * 7) * (beat < 0.3 ? 1 : 0));
  const size = n * (0.36 + 0.05 * pulse);
  for (let y = 0; y < n; y++) for (let x = 0; x < n; x++) {
    const u = (x - (n - 1) / 2) / size;
    const v = -(y - n * 0.46) / size;
    const f = (u * u + v * v - 1) ** 3 - u * u * v * v * v;
    if (f > 0) continue;
    const light = 0.85 - (u + 0.3) * 0.35 - (0.6 - v) * 0.3 + pulse * 0.25;
    px.shade(x, y, f > -0.03 ? light * 0.4 : light, sprite.inks);
  }
}

// A Greek letter spinning about its upright, changing to another letter as it turns edge-on.
const GREEK = ['Σ', 'Ω', 'Δ', 'Ψ', 'λ', 'Φ', 'π', 'Ξ', 'θ', 'Γ', 'μ', 'Λ'];
const glyphMasks = new Map();
function glyphMask(letter, n) {
  const key = letter + n;
  if (!glyphMasks.has(key)) {
    const canvas = document.createElement('canvas');
    canvas.width = canvas.height = n;
    const g = canvas.getContext('2d');
    g.fillStyle = '#fff';
    g.textAlign = 'center';
    g.textBaseline = 'middle';
    g.font = `bold ${Math.round(n * 0.92)}px "Times New Roman", serif`;
    g.fillText(letter, n / 2, n / 2 + n * 0.04);
    const data = g.getImageData(0, 0, n, n).data;
    const mask = new Uint8Array(n * n);
    for (let i = 0; i < n * n; i++) mask[i] = data[i * 4 + 3] > 110 ? 1 : 0;
    glyphMasks.set(key, mask);
  }
  return glyphMasks.get(key);
}
function drawGlyph(px, t, sprite) {
  const n = px.width;
  const angle = t * sprite.speed + sprite.phase;
  const turns = Math.floor(angle / Math.PI + 0.5);
  if (turns !== sprite.turns) {
    sprite.turns = turns;
    sprite.letter = GREEK[(sprite.seed + turns * 5) % GREEK.length];
  }
  const width = Math.cos(angle);
  const mask = glyphMask(sprite.letter, n);
  const back = width < 0;
  const span = Math.max(0.08, Math.abs(width));
  for (let y = 0; y < n; y++) for (let x = 0; x < n; x++) {
    const u = (x - (n - 1) / 2) / span + (n - 1) / 2;
    const source = Math.round(back ? n - 1 - u : u);
    if (source < 0 || source >= n || !mask[y * n + source]) continue;
    const light = (back ? 0.35 : 0.55 + 0.45 * span) - (y / n) * 0.25;
    px.shade(x, y, light, sprite.inks);
  }
}

const KINDS = {
  cube: { size: [18, 18], draw: drawCube },
  eye: { size: [17, 11], draw: drawEye },
  heart: { size: [13, 12], draw: drawHeart },
  glyph: { size: [16, 16], draw: drawGlyph },
};
// The order they are handed out in: mostly cubes, eyes and letters, a few hearts.
const LINEUP = [
  ['cube', [INK.dark, INK.grey, INK.white]], ['eye', [INK.dim, INK.cyan, INK.white]],
  ['glyph', [INK.dim, INK.light, INK.white]], ['cube', [INK.brown, INK.orange, INK.yellow]],
  ['heart', [INK.deep, INK.pink, INK.rose]], ['glyph', [INK.dim, INK.grey, INK.white]],
  ['eye', [INK.dim, INK.orange, INK.yellow]], ['cube', [INK.dark, INK.dim, INK.light]],
  ['glyph', [INK.brown, INK.orange, INK.yellow]], ['eye', [INK.dim, INK.pink, INK.white]],
  ['cube', [INK.dark, INK.grey, INK.cyan]], ['heart', [INK.deep, INK.pink, INK.rose]],
  ['glyph', [INK.dim, INK.cyan, INK.white]],
];

const crumbs = document.createElement('canvas');
crumbs.className = 'crumbs';
crumbs.setAttribute('aria-hidden', 'true');
document.body.append(crumbs);
const flying = [];
const sprites = [];
const STILL_SPRITES = matchMedia('(prefers-reduced-motion: reduce)').matches;
function paint(sprite, t) {
  sprite.pixels.clear();
  KINDS[sprite.kind].draw(sprite.pixels, t, sprite);
  sprite.canvas.getContext('2d').putImageData(sprite.pixels.image, 0, 0);
}
function burst(sprite) {
  const canvas = sprite.canvas;
  if (canvas.classList.contains('gone')) return;
  const box = canvas.getBoundingClientRect();
  const { width, height, image } = sprite.pixels;
  for (let y = 0; y < height; y++) for (let x = 0; x < width; x++) {
    const i = (y * width + x) * 4;
    if (!image.data[i + 3]) continue;
    const angle = Math.random() * Math.PI * 2;
    const speed = 60 + Math.random() * 220;
    flying.push({
      x: box.left + x * PIXEL, y: box.top + y * PIXEL,
      colour: `rgb(${image.data[i]},${image.data[i + 1]},${image.data[i + 2]})`,
      vx: Math.cos(angle) * speed, vy: Math.sin(angle) * speed - 160, life: 1,
    });
  }
  canvas.classList.add('gone');
  Sound.blip(0.22);
  // Back together, pixelating in again.
  setTimeout(() => {
    canvas.classList.remove('gone', 'awake');
    requestAnimationFrame(() => requestAnimationFrame(() => canvas.classList.add('awake')));
  }, 1400);
  if (flying.length && !crumbs.running) requestAnimationFrame(fly);
}
function fly() {
  crumbs.running = true;
  const ratio = window.devicePixelRatio || 1;
  if (crumbs.width !== Math.round(innerWidth * ratio) || crumbs.height !== Math.round(innerHeight * ratio)) {
    crumbs.width = Math.round(innerWidth * ratio);
    crumbs.height = Math.round(innerHeight * ratio);
  }
  const g = crumbs.getContext('2d');
  g.setTransform(ratio, 0, 0, ratio, 0, 0);
  g.clearRect(0, 0, innerWidth, innerHeight);
  const step = 1 / 60;
  for (const bit of flying) {
    bit.vy += 520 * step;
    bit.x += bit.vx * step;
    bit.y += bit.vy * step;
    bit.life -= step * 0.9;
    g.globalAlpha = Math.max(0, bit.life);
    g.fillStyle = bit.colour;
    g.fillRect(Math.round(bit.x), Math.round(bit.y), PIXEL, PIXEL);
  }
  g.globalAlpha = 1;
  for (let i = flying.length - 1; i >= 0; i--) if (flying[i].life <= 0) flying.splice(i, 1);
  if (flying.length) requestAnimationFrame(fly);
  else {
    g.clearRect(0, 0, innerWidth, innerHeight);
    crumbs.running = false;
  }
}
const waking = new IntersectionObserver((entries) => {
  for (const entry of entries) {
    const sprite = sprites.find((s) => s.canvas === entry.target);
    sprite.seen = entry.isIntersecting;
    if (entry.isIntersecting) entry.target.classList.add('awake');
  }
}, { threshold: 0.3 });
let handed = 0;
[...document.querySelectorAll('main > section')].forEach((section, index) => {
  const count = index % 3 === 1 ? 2 : 1;
  for (let k = 0; k < count; k++) {
    const [kind, inks] = LINEUP[handed % LINEUP.length];
    const [width, height] = KINDS[kind].size;
    const canvas = document.createElement('canvas');
    canvas.width = width;
    canvas.height = height;
    canvas.style.width = `${width * PIXEL}px`;
    canvas.style.height = `${height * PIXEL}px`;
    canvas.className = `critter ${(index + k) % 2 ? 'right' : 'left'}`;
    canvas.setAttribute('aria-hidden', 'true');
    // Where it would like to be, as a share of its section's height; placeCritters() finds
    // the nearest spot to that which covers nothing.
    canvas.dataset.side = (index + k) % 2 ? 'right' : 'left';
    canvas.dataset.wish = String((12 + ((index * 37 + k * 41) % 70)) / 100);
    canvas.style.animationDelay = `${((index + k) % 5) * -0.4}s`;
    const sprite = {
      kind, inks, canvas, pixels: new Pixels(width, height), seen: false, seed: handed * 7,
      phase: handed * 1.7, speed: 0.7 + (handed % 3) * 0.25, blinkAt: 1 + (handed % 4), turns: null,
    };
    handed += 1;
    sprites.push(sprite);
    paint(sprite, 0);
    canvas.addEventListener('click', () => burst(sprite));
    section.append(canvas);
    waking.observe(canvas);
  }
});
// The sprites live in the margins, and never cover a console, words, code or a picture. Each
// takes the free spot in the margin nearest to where it would like to be, on its own side
// first, then the other; with no free spot, it stays away.
const KEEP_CLEAR = [
  '.live', 'main section .copy > *', '.code', '.hero-text > *', '.features article', '.cards article',
  '.apps > :not(.cards):not(.critter)', '.start > :not(.critter)', '.door-picture', '.door .copy > *',
  '.top', '.rail',
].join(', ');
function placeCritters() {
  const wide = window.innerWidth;
  const page = (box) => ({ left: box.left, right: box.right, top: box.top + scrollY, bottom: box.bottom + scrollY });
  const pad = 14;
  const blocked = [...document.querySelectorAll(KEEP_CLEAR)]
    .map((element) => element.getBoundingClientRect())
    .filter((box) => box.width && box.height)
    .map(page);
  const taken = [];
  const free = (box) => box.left >= 8 && box.right <= wide - 8
    && ![...blocked, ...taken].some((other) => box.left < other.right + pad && box.right > other.left - pad
      && box.top < other.bottom + pad && box.bottom > other.top - pad);
  for (const { canvas } of sprites) {
    const section = canvas.parentElement;
    if (getComputedStyle(canvas).display === 'none' || !section) continue;
    const home = page(section.getBoundingClientRect());
    const [width, height] = [canvas.offsetWidth, canvas.offsetHeight];
    const wish = home.top + Number(canvas.dataset.wish) * (home.bottom - home.top);
    const sides = canvas.dataset.side === 'right' ? ['right', 'left'] : ['left', 'right'];
    let spot = null;
    // Nearest first: a step at a time above and below where it would like to be.
    search: for (let step = 0; step * 24 <= home.bottom - home.top; step += 1) {
      for (const top of step ? [wish + step * 24, wish - step * 24] : [wish]) {
        if (top < home.top || top + height > home.bottom) continue;
        for (const side of sides) {
          // Just outside the page's column, then further out, toward the edge of the window.
          for (const out of [1.6, 4, 7]) {
            const left = side === 'left' ? home.left - out * 16 - width : home.right + out * 16;
            const box = { left, right: left + width, top, bottom: top + height };
            if (free(box)) { spot = box; break search; }
          }
        }
      }
    }
    canvas.classList.toggle('placed', Boolean(spot));
    if (!spot) continue;
    taken.push(spot);
    canvas.style.left = `${spot.left - home.left}px`;
    canvas.style.top = `${spot.top - home.top}px`;
  }
}
let placing = null;
const replace = () => {
  clearTimeout(placing);
  placing = setTimeout(placeCritters, 150);
};
addEventListener('resize', replace);
document.fonts?.ready?.then(replace);
// Consoles measure themselves after the module loads, and sections grow as things come in.
if (window.ResizeObserver) new ResizeObserver(replace).observe(document.querySelector('main') || document.body);
replace();

// Redrawn about twelve times a second, which keeps the pixel-art feel and costs next to nothing.
let lastSprites = 0;
function animateSprites(now) {
  if (now - lastSprites > 80) {
    lastSprites = now;
    for (const sprite of sprites) if (sprite.seen) paint(sprite, now / 1000);
  }
  requestAnimationFrame(animateSprites);
}
if (!STILL_SPRITES) requestAnimationFrame(animateSprites);

// Quotes in their own space above the footer's skulls. Each rises out from behind the skulls
// (which open their mouths and look up as it comes), settles as its scrambled letters resolve,
// stays long enough to read slowly, then sinks back behind them for the next. They only run
// while the space is on screen.
const quoteBox = document.querySelector('footer .quotes');
if (quoteBox) {
  const list = [...quoteBox.querySelectorAll('.quote-list li')].map((item) => ({
    text: item.querySelector('q').textContent, who: item.querySelector('cite').innerHTML,
  }));
  const card = quoteBox.querySelector('.quote-now');
  const shown = quoteBox.querySelector('.quote-text');
  const who = quoteBox.querySelector('.quote-who');
  const stage = quoteBox.closest('.quote-stage');
  const order = [0, ...list.slice(1).map((_, i) => i + 1).sort(() => Math.random() - 0.5)];
  let turn = 0;
  let visible = false;
  let running = false;
  const wait = (ms) => new Promise((done) => setTimeout(done, ms));
  const whileHidden = async () => { while (!visible) await wait(250); };
  const noise = (c) => (c === ' ' || c === '\n' ? c : NOISE[Math.floor(Math.random() * NOISE.length)]);
  // Just far enough down that the whole quote is behind the skulls.
  const travel = () => quoteBox.style.setProperty('--quote-travel', `${card.offsetHeight + 30}px`);
  function breathe() {
    const chorus = TERMINALS.find((t) => t.canvas.dataset.name === 'chorus');
    if (chorus && chorus.handle !== null) chorus.exports.site_signal(chorus.handle, 3, 0, 0, 0, 0);
  }
  async function cycle() {
    running = true;
    card.classList.add('down');
    for (;;) {
      await whileHidden();
      const quote = list[order[turn++ % order.length]];
      who.innerHTML = quote.who;
      shown.textContent = quote.text;
      travel();
      breathe();
      card.classList.remove('down', 'sinking');
      card.classList.add('rising');
      // Scrambled on the way up, resolving left to right as it settles.
      const started = performance.now();
      for (;;) {
        const done = Math.min(1, (performance.now() - started) / 1500);
        const fixed = Math.floor(quote.text.length * Math.min(1, done * 1.25));
        shown.textContent = quote.text.slice(0, fixed) + [...quote.text.slice(fixed)].map(noise).join('');
        if (done >= 1) break;
        await wait(40);
      }
      shown.textContent = quote.text;
      // Long enough to read slowly: about nine seconds plus a little for every letter.
      await wait(9000 + quote.text.length * 55);
      await whileHidden();
      card.classList.remove('rising');
      card.classList.add('sinking');
      await wait(1250);
      card.classList.remove('sinking');
      card.classList.add('down');
      shown.textContent = '';
      who.innerHTML = '';
      await wait(700);
    }
  }
  new IntersectionObserver((entries) => {
    visible = entries.some((entry) => entry.isIntersecting);
    if (visible && !running) cycle();
  }, { threshold: 0.35 }).observe(stage);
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
  if (backdropSwitch) backdropSwitch.textContent = `Background: ${on ? 'on' : 'off'}`;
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

// What the rest of the page may use: the module once it has loaded (the ASCII studio paints
// with it), and a glitch in the sound and the picture for a change of scene.
window.TRendSite = {
  ready: start(),
  glitch() {
    Sound.blip(0.3);
    Sound.bend();
    document.documentElement.classList.add('glitching');
    setTimeout(() => document.documentElement.classList.remove('glitching'), 240);
  },
};
