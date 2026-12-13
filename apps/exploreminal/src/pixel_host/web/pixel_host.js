// ExploreMinal pixel view: the GPU reconstruction of TRend's subcell image (Surface::pixels()), live.
//
//   /api/frame (pixels() RGBA + source_mapping().content() placement + β)
//     → RGBA8 texture
//     → pass 1: footprint compensation [−β, 1+2β, −β] inside the image, horizontal then vertical
//     → pass 2: Catmull-Rom from the subcell columns onto the display columns
//     → pass 3: Catmull-Rom onto the display rows → 1600×960
//
// The same math as src/pixel_host/recon.rs (the CPU reference, served by /api/cpu), in float.
'use strict';

// The key ExploreMinal put in this page's address; the frames are only handed out with it.
const KEY = encodeURIComponent(new URLSearchParams(location.search).get('key') || '');

const $ = (id) => document.getElementById(id);
const glCanvas = $('gl');
const cpuCanvas = $('cpu');
const cpuCtx = cpuCanvas.getContext('2d');
let mode = 'gpu';
let latest = null; // { meta, pixels }
let seq = 0;
const fps = [];
let gpuMs = null;
let cpuMs = null;

// ───────────────────────────────── WebGL2 ─────────────────────────────────

const gl = glCanvas.getContext('webgl2', { antialias: false, alpha: false, depth: false, stencil: false, preserveDrawingBuffer: true });
const gpuOk = !!gl && !!gl.getExtension('EXT_color_buffer_float');
const timerExt = gpuOk ? gl.getExtension('EXT_disjoint_timer_query_webgl2') : null;

const VS = `#version 300 es
void main() {
  vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
  gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}`;

const COMMON = `#version 300 es
precision highp float;
precision highp int;
out vec4 o;
vec4 catmullRom(float f) {
  const float a = -0.5;
  vec4 x = abs(vec4(f + 1.0, f, 1.0 - f, 2.0 - f));
  vec4 near = (a + 2.0) * x * x * x - (a + 3.0) * x * x + 1.0;
  vec4 far = a * x * x * x - 5.0 * a * x * x + 8.0 * a * x - 4.0 * a;
  return mix(far, near, vec4(lessThanEqual(x, vec4(1.0)))) * vec4(lessThan(x, vec4(2.0)));
}
`;

const FS_PRE = COMMON + `
uniform highp sampler2D uSrc;
uniform ivec4 uSub;
uniform vec2 uBeta;
vec3 at(ivec2 p) { vec4 t = texelFetch(uSrc, p, 0); return t.a > 0.0 ? t.rgb * 255.0 : vec3(0.0); }
vec3 xf(ivec2 p) {
  vec3 v = at(p);
  vec3 l = at(ivec2(max(p.x - 1, uSub.x), p.y));
  vec3 r = at(ivec2(min(p.x + 1, uSub.z - 1), p.y));
  return v + uBeta.x * (2.0 * v - l - r);
}
void main() {
  ivec2 p = ivec2(gl_FragCoord.xy);
  if (p.x < uSub.x || p.x >= uSub.z || p.y < uSub.y || p.y >= uSub.w) { o = vec4(at(p), 1.0); return; }
  vec3 v = xf(p);
  vec3 u = xf(ivec2(p.x, max(p.y - 1, uSub.y)));
  vec3 d = xf(ivec2(p.x, min(p.y + 1, uSub.w - 1)));
  o = vec4(v + uBeta.y * (2.0 * v - u - d), 1.0);
}`;

const FS_HOR = COMMON + `
uniform highp sampler2D uPre;
uniform ivec4 uSub;
uniform ivec4 uDisp;
void main() {
  ivec2 p = ivec2(gl_FragCoord.xy);
  if (p.x < uDisp.x || p.x >= uDisp.z) { o = vec4(0.0); return; }
  float u = float(uSub.x) + (float(p.x) + 0.5 - float(uDisp.x)) * float(uSub.z - uSub.x) / float(uDisp.z - uDisp.x) - 0.5;
  float i0 = floor(u);
  vec4 w = catmullRom(u - i0);
  int b = int(i0) - 1;
  vec3 s = vec3(0.0);
  for (int k = 0; k < 4; k++) s += w[k] * texelFetch(uPre, ivec2(clamp(b + k, uSub.x, uSub.z - 1), p.y), 0).rgb;
  o = vec4(s, 1.0);
}`;

const FS_VER = COMMON + `
uniform highp sampler2D uHor;
uniform ivec4 uSub;
uniform ivec4 uDisp;
uniform int uHeight;
void main() {
  int x = int(gl_FragCoord.x);
  int y = uHeight - 1 - int(gl_FragCoord.y);
  if (x < uDisp.x || x >= uDisp.z || y < uDisp.y || y >= uDisp.w) { o = vec4(0.0, 0.0, 0.0, 1.0); return; }
  float v = float(uSub.y) + (float(y) + 0.5 - float(uDisp.y)) * float(uSub.w - uSub.y) / float(uDisp.w - uDisp.y) - 0.5;
  float i0 = floor(v);
  vec4 w = catmullRom(v - i0);
  int b = int(i0) - 1;
  vec3 s = vec3(0.0);
  for (int k = 0; k < 4; k++) s += w[k] * texelFetch(uHor, ivec2(x, clamp(b + k, uSub.y, uSub.w - 1)), 0).rgb;
  o = vec4(clamp(floor(s + 0.5), 0.0, 255.0) / 255.0, 1.0);
}`;

function program(fs) {
  const p = gl.createProgram();
  for (const [type, src] of [[gl.VERTEX_SHADER, VS], [gl.FRAGMENT_SHADER, fs]]) {
    const s = gl.createShader(type);
    gl.shaderSource(s, src);
    gl.compileShader(s);
    if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s));
    gl.attachShader(p, s);
  }
  gl.linkProgram(p);
  if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(p));
  const u = {};
  for (let i = 0; i < gl.getProgramParameter(p, gl.ACTIVE_UNIFORMS); i++) {
    const name = gl.getActiveUniform(p, i).name;
    u[name] = gl.getUniformLocation(p, name);
  }
  return { p, u };
}

let progs = null;
let vao = null;
if (gpuOk) {
  progs = { pre: program(FS_PRE), hor: program(FS_HOR), ver: program(FS_VER) };
  vao = gl.createVertexArray();
}

function texture(internal, w, h) {
  const t = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, t);
  gl.texStorage2D(gl.TEXTURE_2D, 1, internal, w, h);
  for (const [k, v] of [[gl.TEXTURE_MIN_FILTER, gl.NEAREST], [gl.TEXTURE_MAG_FILTER, gl.NEAREST], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) gl.texParameteri(gl.TEXTURE_2D, k, v);
  let fb = null;
  if (internal !== gl.RGBA8) {
    fb = gl.createFramebuffer();
    gl.bindFramebuffer(gl.FRAMEBUFFER, fb);
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, t, 0);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  }
  return { t, fb };
}

let res = null;
function resources(sw, sh, dw) {
  if (res && res.sw === sw && res.sh === sh && res.dw === dw) return res;
  if (res) for (const x of [res.src, res.pre, res.hor]) { gl.deleteTexture(x.t); if (x.fb) gl.deleteFramebuffer(x.fb); }
  res = { sw, sh, dw, src: texture(gl.RGBA8, sw, sh), pre: texture(gl.RGBA32F, sw, sh), hor: texture(gl.RGBA32F, dw, sh) };
  return res;
}

function drawGpu(meta, pixels) {
  const [sw, sh] = meta.sub;
  const [dw, dh] = meta.display;
  const r = resources(sw, sh, dw);
  gl.bindTexture(gl.TEXTURE_2D, r.src.t);
  gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
  gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, sw, sh, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
  const [sx, sy, swc, shc] = meta.subContent;
  const [dx, dy, dwc, dhc] = meta.displayContent;
  const sub = [sx, sy, sx + swc, sy + shc];
  const disp = [dx, dy, dx + dwc, dy + dhc];
  let q = null;
  if (timerExt) { q = gl.createQuery(); gl.beginQuery(timerExt.TIME_ELAPSED_EXT, q); }
  gl.bindVertexArray(vao);
  const pass = (prog, target, w, h, input, extra) => {
    gl.useProgram(prog.p);
    gl.bindFramebuffer(gl.FRAMEBUFFER, target);
    gl.viewport(0, 0, w, h);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, input);
    for (const name of ['uSrc', 'uPre', 'uHor']) if (prog.u[name]) gl.uniform1i(prog.u[name], 0);
    if (prog.u.uSub) gl.uniform4i(prog.u.uSub, ...sub);
    if (prog.u.uDisp) gl.uniform4i(prog.u.uDisp, ...disp);
    extra(prog.u);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  };
  pass(progs.pre, r.pre.fb, sw, sh, r.src.t, (u) => gl.uniform2f(u.uBeta, meta.beta[0], meta.beta[1]));
  pass(progs.hor, r.hor.fb, dw, sh, r.pre.t, () => {});
  pass(progs.ver, null, dw, dh, r.hor.t, (u) => gl.uniform1i(u.uHeight, dh));
  if (q) {
    gl.endQuery(timerExt.TIME_ELAPSED_EXT);
    const poll = () => {
      if (!gl.getQueryParameter(q, gl.QUERY_RESULT_AVAILABLE)) return setTimeout(poll, 4);
      if (!gl.getParameter(timerExt.GPU_DISJOINT_EXT)) gpuMs = gl.getQueryParameter(q, gl.QUERY_RESULT) / 1e6;
      gl.deleteQuery(q);
    };
    setTimeout(poll, 4);
  }
}

async function drawCpu() {
  const r = await fetch(`/api/cpu?key=${KEY}`, { cache: 'no-store' });
  if (r.status !== 200) return;
  cpuMs = parseFloat(r.headers.get('X-Cpu-Ms'));
  const data = new Uint8ClampedArray(await r.arrayBuffer());
  cpuCtx.putImageData(new ImageData(data, 1600, 960), 0, 0);
}

// ───────────────────────────────── page ─────────────────────────────────

function setMode(next) {
  mode = next === 'gpu' && !gpuOk ? 'cpu' : next;
  $('gpuButton').classList.toggle('on', mode === 'gpu');
  $('cpuButton').classList.toggle('on', mode === 'cpu');
  glCanvas.style.display = mode === 'gpu' ? '' : 'none';
  cpuCanvas.style.display = mode === 'cpu' ? 'block' : 'none';
  if (latest) render();
}

function render() {
  const { meta, pixels } = latest;
  if (mode === 'gpu') drawGpu(meta, pixels);
  else drawCpu();
}

function stats() {
  if (!latest) return;
  const m = latest.meta;
  const now = performance.now();
  while (fps.length && now - fps[0] > 1000) fps.shift();
  const time = mode === 'gpu'
    ? (gpuMs == null ? 'GPU (no timer query)' : `GPU ${gpuMs.toFixed(3)} ms`)
    : (cpuMs == null ? 'CPU' : `CPU ${cpuMs.toFixed(2)} ms`);
  $('stats').textContent =
    `${m.encoder} ${m.cols}×${m.rows} · pixels() ${m.sub[0]}×${m.sub[1]} (${(m.pixelsBytes / 1024).toFixed(0)} KB) · ` +
    `content() ${m.subContent[0]},${m.subContent[1]} ${m.subContent[2]}×${m.subContent[3]} → ` +
    `${m.displayContent[0]},${m.displayContent[1]} ${m.displayContent[2]}×${m.displayContent[3]} · ` +
    `m ${m.m[0].toFixed(2)}×${m.m[1].toFixed(2)} q ${m.q[0].toFixed(2)}×${m.q[1].toFixed(2)} β ${m.beta[0].toFixed(3)}/${m.beta[1].toFixed(3)} · ` +
    `${time} · TRend encode ${m.encodeMs.toFixed(1)} ms · ${fps.length} frames/s`;
}

async function loop() {
  for (;;) {
    let r;
    try {
      r = await fetch(`/api/frame?after=${seq}&key=${KEY}`, { cache: 'no-store' });
    } catch (e) {
      $('idle').textContent = 'ExploreMinal is not running (or the pixel view server stopped).';
      $('idle').style.display = '';
      await new Promise((ok) => setTimeout(ok, 1000));
      continue;
    }
    if (r.status === 204) { stats(); continue; }
    const buf = await r.arrayBuffer();
    const n = new DataView(buf).getUint32(0, true);
    const meta = JSON.parse(new TextDecoder().decode(new Uint8Array(buf, 4, n)));
    seq = meta.seq;
    if (meta.idle !== undefined) {
      latest = null;
      $('idle').textContent = meta.idle;
      $('idle').style.display = '';
      $('label').textContent = '—';
      continue;
    }
    $('idle').style.display = 'none';
    $('label').textContent = meta.label;
    document.title = `${meta.label} · ExploreMinal pixel view`;
    latest = { meta, pixels: new Uint8Array(buf, 4 + n) };
    fps.push(performance.now());
    render();
    stats();
  }
}

$('gpuButton').onclick = () => setMode('gpu');
$('cpuButton').onclick = () => setMode('cpu');
document.addEventListener('keydown', (e) => {
  if (e.key === 'g' || e.key === 'G') setMode('gpu');
  if (e.key === 'c' || e.key === 'C') setMode('cpu');
});
if (!gpuOk) {
  $('gpuButton').disabled = true;
  $('gpuButton').title = 'WebGL2 with float render targets is not available: using the CPU reconstruction';
}
setMode(gpuOk ? 'gpu' : 'cpu');
window.__pixelView = { get latest() { return latest; }, get mode() { return mode; }, gpuOk };
loop();
