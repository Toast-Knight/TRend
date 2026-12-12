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
    // Consoles show full colour unless told otherwise.
    this.colours = this.console ? 0 : 1;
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
    const zoom = this.live.querySelector('.zoom');
    if (zoom) zoom.textContent = `${this.zoom}×`;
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
    // The cells' size for the console's quality; the console stays the same size on the page.
    const size = QUALITIES[this.quality][1];
    this.cw = CELL_W * size;
    this.ch = CELL_H * size;
    const usual = Number(this.canvas.dataset.rows) || Math.floor(box.height / CELL_H);
    // On a narrow screen, fewer rows, so a demo is never much taller than it is wide.
    const height = Math.max(12, Math.min(usual, Math.round(Math.floor(box.width / CELL_W) * 0.6))) * CELL_H;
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
    g.textBaseline = 'middle';
    g.textAlign = 'center';
    const size = Math.round(19 * s * (this.ch / CELL_H));
    const font = `${size}px ${FONT}`;
    const bold = `bold ${size}px ${FONT}`;
    let current = '';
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
            if (this.pixels && m & (1 << k)) {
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
      + `<span class="group"><span class="label">Quality</span>${buttons(QUALITIES.map(([label]) => label), 'quality')}</span></span>`;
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
const Sound = {
  context: null,
  master: null,
  buffers: {},
  loading: Promise.resolve(),
  on: true,
  started: false,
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
    this.master.gain.value = this.on ? 1 : 0;
    this.master.connect(this.context.destination);
    this.loading = Promise.all(
      [['glitch', 'audio/glitch.mp3'], ['music', 'audio/beach-awakening.mp3']].map(async ([name, path]) => {
        const bytes = await (await fetch(path)).arrayBuffer();
        this.buffers[name] = await new Promise((done, fail) => this.context.decodeAudioData(bytes, done, fail));
      }),
    ).catch((error) => console.warn('The sound could not be loaded', error));
  },
  // Under the intro, `length` seconds long, then the music.
  async intro(length) {
    if (!this.context) return;
    this.context.resume();
    await this.loading;
    const glitch = this.buffers.glitch;
    if (!glitch) return;
    const now = this.context.currentTime;
    const source = this.context.createBufferSource();
    source.buffer = glitch;
    source.loop = true;
    const gain = this.context.createGain();
    gain.gain.setValueAtTime(0.8, now);
    gain.gain.setValueAtTime(0.8, now + length - 0.6);
    gain.gain.linearRampToValueAtTime(0, now + length + 0.9);
    source.playbackRate.setValueAtTime(1, now);
    source.playbackRate.setValueAtTime(1, now + length * 0.6);
    source.playbackRate.linearRampToValueAtTime(0.75, now + length * 0.95);
    source.connect(gain).connect(this.master);
    source.start(now);
    source.stop(now + length + 1);
    this.music(now + length - 0.4);
  },
  // Beach Awakening, slowing to 45% and looping, from `at` (the audio clock).
  music(at) {
    if (this.started || !this.buffers.music) return;
    this.started = true;
    const start = Math.max(at ?? 0, this.context.currentTime);
    const source = this.context.createBufferSource();
    source.buffer = this.buffers.music;
    source.loop = true;
    const gain = this.context.createGain();
    gain.gain.setValueAtTime(0, start);
    gain.gain.linearRampToValueAtTime(0.7, start + 1.6);
    source.playbackRate.setValueAtTime(0.75, start);
    source.playbackRate.linearRampToValueAtTime(0.45, start + 10);
    source.connect(gain).connect(this.master);
    source.start(start);
    this.song = source;
    this.songGain = gain;
    const later = () => {
      this.glitch(0.3, true);
      setTimeout(later, 7000 + Math.random() * 11000);
    };
    setTimeout(later, (start - this.context.currentTime + 12 + Math.random() * 6) * 1000);
  },
  // A short slice of the glitch, and (with `song`) a stutter or a tape dip in the music.
  glitch(level = 0.3, song = false) {
    const glitch = this.buffers.glitch;
    if (!this.context || !glitch || !this.on || this.context.state !== 'running') return;
    const now = this.context.currentTime;
    const length = 0.15 + Math.random() * 0.5;
    const source = this.context.createBufferSource();
    source.buffer = glitch;
    source.playbackRate.value = 0.8 + Math.random() * 0.5;
    const gain = this.context.createGain();
    gain.gain.value = level;
    source.connect(gain).connect(this.master);
    source.start(now, Math.random() * (glitch.duration - length), length);
    if (song && this.song) {
      if (Math.random() < 0.5) {
        const rate = this.song.playbackRate;
        rate.cancelScheduledValues(now);
        rate.setValueAtTime(0.45, now);
        rate.linearRampToValueAtTime(0.3, now + length * 0.6);
        rate.linearRampToValueAtTime(0.45, now + length + 0.15);
      } else {
        const volume = this.songGain.gain;
        volume.cancelScheduledValues(now);
        let time = now;
        for (let i = 0; i < 6; i++) {
          volume.setValueAtTime(i % 2 ? 0.7 : 0.06, time);
          time += length / 6;
        }
        volume.setValueAtTime(0.7, time);
      }
      document.documentElement.classList.add('glitching');
      setTimeout(() => document.documentElement.classList.remove('glitching'), 240);
    }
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
    this.master.gain.setTargetAtTime(on ? 1 : 0, this.context.currentTime, 0.05);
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
// page. They pixelate in as they are scrolled to, bob, wiggle under the pointer, and burst
// into pixels when clicked (with a blip of the glitch), then put themselves back together.
const PIXEL_COLOURS = {
  w: '#e4e4e4', g: '#8a8a8a', d: '#3a3a3a', o: '#ff8700', y: '#ffd700', r: '#af5f00',
  c: '#5fd7ff', p: '#ff005f', k: '#000000',
};
const SPRITES = [
  ['...wwwww...', '.wwwwwwwww.', 'wwwwwwwwwww', 'ww...w...ww', 'ww...w...ww', 'wwwwwdwwwww',
    '.wwww.wwww.', '..wwwwwww..', '..w.w.w.w..', '..wwwwwww..'],
  ['.....yy.....', '...yyyyyy...', '.yyyyyyyyyy.', 'oyyyyyyyyyyr', 'oooyyyyyyrrr', 'oooooyyrrrrr',
    'oooooorrrrrr', 'oooooorrrrrr', 'oooooorrrrrr', '.ooooorrrrr.', '...ooorrr...', '.....or.....'],
  ['gggggggg..', 'gddddddgg.', 'gddddwdggg', 'gddddwdggg', 'gggggggggg', 'gwwwwwwwwg', 'gwccccccwg',
    'gwwwwwwwwg', 'gwccccccwg', 'gggggggggg'],
  ['...wwww...', '.wwwwwwww.', 'wwwwwwwwww', 'ww.www.www', 'ww.www.www', 'wwwwwwwwww', 'wwwwwwwwww',
    'wwwwwwwwww', 'wwwwwwwwww', 'w.ww.ww.ww'],
  ['d.......', 'dd......', 'dwd.....', 'dwwd....', 'dwwwd...', 'dwwwwd..', 'dwwwwwd.', 'dwwwwwwd',
    'dwwwdddd', 'dwdwd...', 'dd.dwd..', '....dd..'],
  ['gggggggggggg', 'gkkkkkkkkkkg', 'gkckkkkkkkkg', 'gkkckkkkkkkg', 'gkckkcccckkg', 'gkkkkkkkkkkg',
    'gggggggggggg', '....gggg....', '..gggggggg..'],
  ['.pp...pp.', 'ppppppppp', 'ppppppppp', 'ppppppppp', '.ppppppp.', '..ppppp..', '...ppp...', '....p....'],
  ['....y....', '....y....', '...yyy...', 'yyyyyyyyy', '.yyyyyyy.', '..yyyyy..', '.yyy.yyy.', '.yy...yy.',
    'y.......y'],
];
const PIXEL = 5;
const crumbs = document.createElement('canvas');
crumbs.className = 'crumbs';
crumbs.setAttribute('aria-hidden', 'true');
document.body.append(crumbs);
const flying = [];
function drawSprite(canvas, rows) {
  canvas.width = rows[0].length;
  canvas.height = rows.length;
  canvas.style.width = `${canvas.width * PIXEL}px`;
  canvas.style.height = `${canvas.height * PIXEL}px`;
  const g = canvas.getContext('2d');
  rows.forEach((line, y) => [...line].forEach((key, x) => {
    if (PIXEL_COLOURS[key]) {
      g.fillStyle = PIXEL_COLOURS[key];
      g.fillRect(x, y, 1, 1);
    }
  }));
}
function burst(sprite) {
  if (sprite.classList.contains('gone')) return;
  const rows = SPRITES[Number(sprite.dataset.sprite)];
  const box = sprite.getBoundingClientRect();
  rows.forEach((line, y) => [...line].forEach((key, x) => {
    if (!PIXEL_COLOURS[key]) return;
    const angle = Math.random() * Math.PI * 2;
    const speed = 60 + Math.random() * 220;
    flying.push({
      x: box.left + x * PIXEL, y: box.top + y * PIXEL, colour: PIXEL_COLOURS[key],
      vx: Math.cos(angle) * speed, vy: Math.sin(angle) * speed - 160, life: 1,
    });
  }));
  sprite.classList.add('gone');
  Sound.glitch(0.22);
  // Back together, pixelating in again.
  setTimeout(() => {
    sprite.classList.remove('gone', 'awake');
    requestAnimationFrame(() => requestAnimationFrame(() => sprite.classList.add('awake')));
  }, 1400);
  if (flying.length && !crumbs.running) requestAnimationFrame(fly);
}
function fly(now) {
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
    if (!entry.isIntersecting) continue;
    entry.target.classList.add('awake');
    waking.unobserve(entry.target);
  }
}, { threshold: 0.5 });
[...document.querySelectorAll('main > section')].forEach((section, index) => {
  const count = index % 3 === 1 ? 2 : 1;
  for (let k = 0; k < count; k++) {
    const sprite = document.createElement('canvas');
    const which = (index * 3 + k * 5) % SPRITES.length;
    sprite.className = `critter ${(index + k) % 2 ? 'right' : 'left'}`;
    sprite.dataset.sprite = String(which);
    sprite.setAttribute('aria-hidden', 'true');
    sprite.style.top = `${12 + ((index * 37 + k * 41) % 70)}%`;
    sprite.style.animationDelay = `${((index + k) % 5) * -0.4}s`;
    drawSprite(sprite, SPRITES[which]);
    sprite.addEventListener('click', () => burst(sprite));
    section.append(sprite);
    waking.observe(sprite);
  }
});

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

start();
