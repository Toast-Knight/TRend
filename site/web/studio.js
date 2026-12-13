// The ASCII studio's page. All the work (scaling, picking characters, painting them back) is
// TRend, in the WebAssembly module; this file hands it a picture and settings as numbers, puts
// the picture it makes on a canvas, and saves what it makes as files.

'use strict';

// The numbers the module knows each setting by (`Settings::set` in site/demo/src/studio.rs).
const KEYS = {
  columns: 0, style: 1, depth: 2, brightness: 3, contrast: 4, saturation: 5, dither: 6, invert: 7,
  threshold: 8, ramp: 9, tint: 10, cell: 11, scanlines: 12, tear: 13, split: 14, effect: 15,
};

const DEFAULTS = {
  columns: 100, style: 0, depth: 0, brightness: 0, contrast: 0, saturation: 100, dither: 0, invert: 0,
  threshold: 128, ramp: 0, tint: 0, cell: 12, scanlines: 0, tear: 0, split: 0, effect: 1,
};

// Ready-made looks: each is laid over the defaults, leaving the source and its size alone.
const LOOKS = [
  ['Classic', { style: 0, ramp: 0, depth: 3 }],
  ['Colour text', { style: 0, ramp: 2 }],
  ['Mosaic', { style: 1 }],
  ['Fine print', { style: 3 }],
  ['Dot picture', { style: 4 }],
  ['Newsprint', { style: 5, depth: 3, dither: 110, threshold: 128 }],
  ['Phosphor', { style: 0, ramp: 0, tint: 1, scanlines: 1, contrast: 15 }],
  ['Amber', { style: 0, ramp: 1, tint: 2, scanlines: 1 }],
  ['16 colours', { style: 2, depth: 2, dither: 60 }],
  ['Blueprint', { style: 5, tint: 3, invert: 1, threshold: 110 }],
  ['Hot wire', { style: 0, ramp: 3, tint: 4, contrast: 25 }],
  ['Signal lost', { style: 0, ramp: 5, scanlines: 1, tear: 1, split: 1, saturation: 150 }],
];

const SOURCES = ['Your picture', 'Plasma', 'Rings', 'Tunnel', 'Blobs', 'Stars', 'Rain'];
const NUMBER_OF_RAMPS = 6;   // The module's own sets of characters; one more means "your own".
const LONGEST_SIDE = 1600;   // A picture is shrunk to this before it is handed over.
const STILL = matchMedia('(prefers-reduced-motion: reduce)').matches;

const $ = (id) => document.getElementById(id);
const view = $('view');
const context = view.getContext('2d');
const screen = $('screen');
const status = $('status');
const said = $('said');

const state = { ...DEFAULTS };
let playing = !STILL;
let studio = null;         // The module's exports, once it has loaded.
let original = null;       // The picture as it was opened, before turning.
let turns = 0;             // Quarter turns clockwise.
let mirrored = false;
let dirty = true;
let took = 0;              // Milliseconds the last picture took to make.
let started = performance.now();

function say(text, bad = false) {
  said.textContent = text;
  said.classList.toggle('bad', bad);
  clearTimeout(say.timer);
  say.timer = setTimeout(() => { said.textContent = ''; }, 3200);
}

// Settings to the module.

function send() {
  if (!studio) return;
  for (const [name, key] of Object.entries(KEYS)) {
    let value = state[name];
    if (name === 'brightness' || name === 'contrast' || name === 'saturation') value /= 100;
    studio.studio_set(key, value);
  }
  if (state.ramp >= NUMBER_OF_RAMPS) sendOwnCharacters();
  dirty = true;
}

function write(bytes) {
  const pointer = studio.studio_input(bytes.length);
  new Uint8Array(studio.memory.buffer, pointer, bytes.length).set(bytes);
}

function sendOwnCharacters() {
  write(new TextEncoder().encode($('own').value));
  const taken = studio.studio_ramp();
  $('own').setAttribute('aria-invalid', taken ? 'false' : 'true');
  // With too few to use, the first set stands in until there are enough.
  if (!taken) studio.studio_set(KEYS.ramp, 0);
}

// The picture the module makes, onto the canvas.

function animated() {
  return playing && (state.effect !== 0 || state.tear === 1);
}

function render(now) {
  const before = performance.now();
  if (!studio.studio_render((now - started) / 1000)) {
    status.textContent = 'Too large to make: try fewer columns';
    return;
  }
  took = performance.now() - before;
  const width = studio.studio_made(0);
  const height = studio.studio_made(1);
  if (view.width !== width || view.height !== height) {
    view.width = width;
    view.height = height;
    fit();
  }
  const pixels = new Uint8ClampedArray(studio.memory.buffer, studio.studio_pixels(), width * height * 4);
  context.putImageData(new ImageData(pixels, width, height), 0, 0);
  const source = SOURCES[state.effect] ?? SOURCES[1];
  status.textContent = `${animated() ? 'Live' : 'Still'} // ${source} — ${studio.studio_made(2)} × ${studio.studio_made(3)} cells // ${width} × ${height} px // ${took < 10 ? took.toFixed(1) : Math.round(took)} ms`;
  document.body.classList.toggle('still', !animated());
}

// The canvas is as large as fits beside the controls and in the window, keeping its shape.
function fit() {
  const narrow = matchMedia('(max-width: 980px)').matches;
  const room = screen.clientWidth - (narrow ? 12 : 20);
  const tall = Math.max(140, innerHeight * (narrow ? 0.4 : 0.72));
  const scale = Math.min(room / view.width, tall / view.height);
  view.style.width = `${Math.max(1, Math.floor(view.width * scale))}px`;
  view.style.height = `${Math.max(1, Math.floor(view.height * scale))}px`;
  // Made smaller, a picture of letters reads better smoothed; made larger, it stays crisp.
  view.classList.toggle('shrunk', scale * devicePixelRatio < 1);
  const top = document.querySelector('.top');
  document.documentElement.style.setProperty('--top-height', `${top.offsetHeight}px`);
}

let last = 0;
function frame(now) {
  if (studio && !document.hidden) {
    // Moving pictures are made up to thirty times a second; still ones when something changes.
    if (dirty || (animated() && now - last >= 33)) {
      dirty = false;
      last = now;
      render(now);
    }
  }
  requestAnimationFrame(frame);
}

// The controls.

function show() {
  for (const group of document.querySelectorAll('.chips[data-key]')) {
    for (const button of group.querySelectorAll('button')) {
      button.setAttribute('aria-pressed', String(Number(button.dataset.value) === state[group.dataset.key]));
    }
  }
  for (const button of document.querySelectorAll('[data-switch]')) {
    const on = button.dataset.switch === 'playing' ? playing : state[button.dataset.switch] === 1;
    button.setAttribute('aria-pressed', String(on));
  }
  for (const input of document.querySelectorAll('.slider input')) {
    input.value = state[input.id];
    input.nextElementSibling.textContent = state[input.id];
  }
  // Controls that only mean something for one style or one choice.
  for (const element of document.querySelectorAll('.only')) {
    const [name, value] = element.dataset.when.split('=');
    element.hidden = state[name] !== Number(value);
  }
  $('picture-chip').hidden = original === null;
  $('picture-tools').hidden = original === null || state.effect !== 0;
  for (const button of $('looks').children) {
    const look = LOOKS[Number(button.dataset.look)][1];
    const wearing = Object.keys(DEFAULTS).every((name) =>
      ['columns', 'effect', 'cell'].includes(name) || state[name] === (look[name] ?? DEFAULTS[name]));
    button.setAttribute('aria-pressed', String(wearing));
  }
}

function change(name, value) {
  state[name] = value;
  send();
  show();
}

function wire() {
  LOOKS.forEach(([name], index) => {
    const button = document.createElement('button');
    button.type = 'button';
    button.dataset.look = index;
    button.textContent = name;
    $('looks').append(button);
  });
  $('looks').addEventListener('click', (event) => {
    const button = event.target.closest('button');
    if (!button) return;
    const { columns, effect, cell } = state;
    Object.assign(state, DEFAULTS, LOOKS[Number(button.dataset.look)][1], { columns, effect, cell });
    send();
    show();
  });
  for (const group of document.querySelectorAll('.chips[data-key]')) {
    group.addEventListener('click', (event) => {
      const button = event.target.closest('button');
      if (button) change(group.dataset.key, Number(button.dataset.value));
    });
  }
  for (const button of document.querySelectorAll('[data-switch]')) {
    button.addEventListener('click', () => {
      if (button.dataset.switch === 'playing') {
        playing = !playing;
        dirty = true;
        show();
      } else {
        change(button.dataset.switch, state[button.dataset.switch] ? 0 : 1);
      }
    });
  }
  for (const input of document.querySelectorAll('.slider input')) {
    input.addEventListener('input', () => change(input.id, Number(input.value)));
  }
  $('own').addEventListener('input', () => { send(); });
  $('reset').addEventListener('click', () => {
    const { effect } = state;
    Object.assign(state, DEFAULTS, { effect });
    send();
    show();
    say('Back to the start');
  });
  $('controls').addEventListener('submit', (event) => event.preventDefault());

  $('open').addEventListener('click', () => $('file').click());
  view.addEventListener('click', () => $('file').click());
  $('file').addEventListener('change', () => {
    if ($('file').files[0]) open($('file').files[0]);
    $('file').value = '';
  });
  $('turn').addEventListener('click', () => { turns = (turns + 1) % 4; hand(); });
  $('mirror').addEventListener('click', () => { mirrored = !mirrored; hand(); });

  // A picture dropped anywhere on the page, or pasted.
  let over = 0;
  addEventListener('dragenter', (event) => { event.preventDefault(); over += 1; document.body.classList.add('dropping'); });
  addEventListener('dragover', (event) => event.preventDefault());
  addEventListener('dragleave', () => { over = Math.max(0, over - 1); if (!over) document.body.classList.remove('dropping'); });
  addEventListener('drop', (event) => {
    event.preventDefault();
    over = 0;
    document.body.classList.remove('dropping');
    const file = [...(event.dataTransfer?.files ?? [])].find((entry) => entry.type.startsWith('image/'));
    if (file) open(file); else say('That is not a picture', true);
  });
  addEventListener('paste', (event) => {
    const item = [...(event.clipboardData?.items ?? [])].find((entry) => entry.type.startsWith('image/'));
    if (item) { event.preventDefault(); open(item.getAsFile()); }
  });

  for (const id of ['save-png', 'save-png-2']) $(id).addEventListener('click', savePicture);
  for (const id of ['copy-text', 'copy-text-2']) $(id).addEventListener('click', copyText);
  $('save-txt').addEventListener('click', () => save(new Blob([text(0)], { type: 'text/plain;charset=utf-8' }), 'trend-ascii.txt'));
  $('save-ans').addEventListener('click', () => save(new Blob([text(1)], { type: 'text/plain;charset=utf-8' }), 'trend-ascii.ans'));
  $('save-html').addEventListener('click', () => save(new Blob([webPage()], { type: 'text/html;charset=utf-8' }), 'trend-ascii.html'));

  addEventListener('resize', fit);
  document.addEventListener('visibilitychange', () => { dirty = true; });
}

// A picture in.

async function open(file) {
  try {
    // The browser decodes it, and turns it the way the camera said it was held.
    original = await createImageBitmap(file, { imageOrientation: 'from-image' });
  } catch (error) {
    say('That picture could not be read', true);
    return;
  }
  turns = 0;
  mirrored = false;
  hand();
  say(`${file.name || 'Picture'} opened`);
}

// Hands the opened picture to the module, turned and mirrored as asked, on black.
function hand() {
  if (!original || !studio) return;
  const sideways = turns % 2 === 1;
  const shrink = Math.min(1, LONGEST_SIDE / Math.max(original.width, original.height));
  const width = Math.max(1, Math.round((sideways ? original.height : original.width) * shrink));
  const height = Math.max(1, Math.round((sideways ? original.width : original.height) * shrink));
  const sheet = document.createElement('canvas');
  sheet.width = width;
  sheet.height = height;
  const pen = sheet.getContext('2d', { willReadFrequently: true });
  pen.fillStyle = '#000';
  pen.fillRect(0, 0, width, height);
  pen.translate(width / 2, height / 2);
  pen.rotate(turns * Math.PI / 2);
  if (mirrored) pen.scale(-1, 1);
  const [across, down] = sideways ? [height, width] : [width, height];
  pen.imageSmoothingQuality = 'high';
  pen.drawImage(original, -across / 2, -down / 2, across, down);
  const pixels = pen.getImageData(0, 0, width, height).data;
  write(pixels);
  if (!studio.studio_picture(width, height)) {
    say('That picture is too large', true);
    return;
  }
  change('effect', 0);
}

// What was made, out.

function text(kind) {
  const length = studio.studio_export(kind);
  return new TextDecoder().decode(new Uint8Array(studio.memory.buffer, studio.studio_text(), length));
}

function save(blob, name) {
  const link = document.createElement('a');
  link.href = URL.createObjectURL(blob);
  link.download = name;
  document.body.append(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(link.href), 4000);
  say(`Saved ${name}`);
}

function savePicture() {
  view.toBlob((blob) => {
    if (blob) save(blob, 'trend-ascii.png'); else say('The picture could not be saved', true);
  }, 'image/png');
}

async function copyText() {
  const copy = text(0);
  try {
    await navigator.clipboard.writeText(copy);
  } catch (error) {
    // Older browsers, and pages not allowed the clipboard: the long way round.
    const box = document.createElement('textarea');
    box.value = copy;
    box.style.position = 'fixed';
    box.style.opacity = '0';
    document.body.append(box);
    box.select();
    const done = document.execCommand('copy');
    box.remove();
    if (!done) { say('Copying is not allowed here', true); return; }
  }
  say('Text copied: paste it in a fixed-width font');
}

// The cells as a page of its own: one <span> for each run of the same colours.
function webPage() {
  const escape = (value) => value.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
  const ink = ['#e4e4e4', '#33ff66', '#ffb000', '#5fd7ff', '#ff005f', '#e4e4e4'][state.tint];
  let fore = null;
  let back = null;
  let out = '';
  // The module writes every colour in full for this: ESC[38;2;r;g;bm, 48 for the background,
  // 39 and 49 for none, 0 at the end of a line.
  for (const part of text(2).split(/(\x1b\[[0-9;]*m)/)) {
    if (!part) continue;
    if (!part.startsWith('\x1b[')) {
      const style = [fore && `color:${fore}`, back && `background:${back}`].filter(Boolean).join(';');
      out += style ? `<span style="${style}">${escape(part)}</span>` : escape(part);
      continue;
    }
    const codes = part.slice(2, -1).split(';').map(Number);
    for (let index = 0; index < codes.length; index += 1) {
      const code = codes[index];
      if (code === 0) { fore = null; back = null; }
      else if (code === 39) fore = null;
      else if (code === 49) back = null;
      else if ((code === 38 || code === 48) && codes[index + 1] === 2) {
        const colour = `rgb(${codes[index + 2]},${codes[index + 3]},${codes[index + 4]})`;
        if (code === 38) fore = colour; else back = colour;
        index += 4;
      }
    }
  }
  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>ASCII art</title>
<style>
html { background: #000; }
pre { margin: 1rem; color: ${ink}; font: 12px/1 "Cascadia Mono", "DejaVu Sans Mono", Menlo, Consolas, monospace; }
</style>
</head>
<body>
<pre>${out}</pre>
</body>
</html>
`;
}

// Starting up.

async function start() {
  wire();
  show();
  try {
    const response = await fetch('trend_site.wasm');
    if (!response.ok) throw new Error(`HTTP ${response.status}`);
    const module = await WebAssembly.instantiate(await response.arrayBuffer(), {});
    studio = module.instance.exports;
  } catch (error) {
    status.textContent = 'TRend could not be loaded: reload the page to try again';
    console.error(error);
    return;
  }
  // The fonts decide how tall the top bar is, and so where the picture is held.
  if (document.fonts?.ready) document.fonts.ready.then(fit);
  send();
  fit();
  requestAnimationFrame(frame);
}

start();
