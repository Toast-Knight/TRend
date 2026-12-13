// Drawing cells on the graphics card, for the consoles and the ASCII Studio when GPU drawing is
// switched on. TRend still picks every character and colour; this only paints them.
//
// Each character's shape is drawn once into an atlas (a sheet of shapes, white on clear), and
// each frame the page sends three small pictures, one pixel a cell: which shape, the ink and
// the paper. One pass of the graphics card then paints every pixel of the screen at once: it
// finds the cell the pixel is in, looks up that cell's shape, and mixes paper and ink by how
// much of the shape covers the pixel. On the CPU the same frame is thousands of separate
// drawing calls, one or more for every cell.

'use strict';

class CellPainter {
  /** Whether this browser can draw with WebGL 2 at all. */
  static available() {
    try {
      return Boolean(document.createElement('canvas').getContext('webgl2'));
    } catch (error) {
      return false;
    }
  }

  constructor(canvas) {
    const gl = canvas.getContext('webgl2', {
      alpha: true, premultipliedAlpha: true, antialias: false, preserveDrawingBuffer: true,
    });
    if (!gl) throw new Error('WebGL 2 is not available');
    this.gl = gl;
    this.canvas = canvas;
    this.columns = 64;          // Shapes across the atlas.
    this.cell = [0, 0];         // One shape's size in the atlas, in pixels.
    this.slots = new Map();     // Shape key -> place in the atlas; 0 is the blank shape.
    this.atlas = document.createElement('canvas');
    this.pen = this.atlas.getContext('2d', { willReadFrequently: false });
    this.dirty = true;
    this.data = { slot: new Uint8Array(0), ink: new Uint8Array(0), paper: new Uint8Array(0) };

    const vertex = `#version 300 es
      void main() {
        // One triangle that covers the whole canvas.
        vec2 corner = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
        gl_Position = vec4(corner * 2.0 - 1.0, 0.0, 1.0);
      }`;
    const fragment = `#version 300 es
      precision highp float;
      uniform sampler2D atlas, slots, inks, papers;
      uniform vec2 grid, cellPixels, origin, atlasCell, atlasSize;
      uniform float atlasColumns, canvasHeight, scanLines, split;
      out vec4 colour;

      // The colour at pixel p (from the top left), premultiplied.
      vec4 at(vec2 p) {
        vec2 c = origin + p / cellPixels;
        if (c.x < 0.0 || c.y < 0.0 || c.x >= grid.x || c.y >= grid.y) return vec4(0.0);
        vec2 cell = floor(c);
        vec2 inside = c - cell;
        vec2 uv = (cell + 0.5) / grid;
        vec4 s = texture(slots, uv);
        float slot = floor(s.r * 255.0 + 0.5) + floor(s.g * 255.0 + 0.5) * 256.0;
        vec4 ink = texture(inks, uv);
        vec4 paper = texture(papers, uv);
        float cover = 0.0;
        if (slot > 0.5) {
          vec2 place = vec2(mod(slot, atlasColumns), floor(slot / atlasColumns));
          vec2 texel = min(floor(inside * atlasCell), atlasCell - 1.0);
          cover = texture(atlas, (place * atlasCell + texel + 0.5) / atlasSize).a;
        }
        return vec4(ink.rgb * cover + paper.rgb * paper.a * (1.0 - cover), cover + paper.a * (1.0 - cover));
      }

      void main() {
        vec2 p = vec2(gl_FragCoord.x, canvasHeight - gl_FragCoord.y);
        vec4 here = at(p);
        if (split > 0.0) {
          // Red pulled one way and blue the other, as the studio's colour split does; at the
          // edges each takes the last pixel there is.
          float right = (grid.x - origin.x) * cellPixels.x - 0.5;
          here.r = at(vec2(clamp(p.x - split, 0.5, right), p.y)).r;
          here.b = at(vec2(clamp(p.x + split, 0.5, right), p.y)).b;
        }
        if (scanLines > 0.0 && mod(floor(p.y), 4.0) >= 2.0) here.rgb *= 150.0 / 255.0;
        colour = here;
      }`;
    const program = gl.createProgram();
    for (const [kind, source] of [[gl.VERTEX_SHADER, vertex], [gl.FRAGMENT_SHADER, fragment]]) {
      const shader = gl.createShader(kind);
      gl.shaderSource(shader, source);
      gl.compileShader(shader);
      if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(shader));
      gl.attachShader(program, shader);
    }
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(program));
    this.program = program;
    this.uniform = {};
    for (const name of ['atlas', 'slots', 'inks', 'papers', 'grid', 'cellPixels', 'origin', 'atlasCell',
      'atlasSize', 'atlasColumns', 'canvasHeight', 'scanLines', 'split']) {
      this.uniform[name] = gl.getUniformLocation(program, name);
    }
    this.textures = ['atlas', 'slots', 'inks', 'papers'].map(() => {
      const texture = gl.createTexture();
      gl.bindTexture(gl.TEXTURE_2D, texture);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
      return texture;
    });
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
  }

  /** Starts a new atlas for shapes `width` by `height` pixels, unless that is the size already. */
  shapes(width, height) {
    width = Math.max(1, Math.round(width));
    height = Math.max(1, Math.round(height));
    if (this.cell[0] === width && this.cell[1] === height) return;
    this.cell = [width, height];
    this.slots.clear();
    this.slots.set('blank', 0);
    this.atlas.width = this.columns * width;
    this.atlas.height = 8 * height;
    this.pen = this.atlas.getContext('2d');
    this.dirty = true;
  }

  /** The place of shape `key` in the atlas, drawing it with `draw(pen, x, y, width, height)`
   *  (white on clear) the first time it is asked for. */
  slot(key, draw) {
    let slot = this.slots.get(key);
    if (slot !== undefined) return slot;
    slot = this.slots.size;
    const [width, height] = this.cell;
    const rows = Math.floor(slot / this.columns) + 1;
    if (rows * height > this.atlas.height) {
      // A taller sheet, keeping the shapes already on it.
      const old = document.createElement('canvas');
      old.width = this.atlas.width;
      old.height = this.atlas.height;
      old.getContext('2d').drawImage(this.atlas, 0, 0);
      this.atlas.height *= 2;
      this.pen = this.atlas.getContext('2d');
      this.pen.drawImage(old, 0, 0);
    }
    const x = (slot % this.columns) * width;
    const y = Math.floor(slot / this.columns) * height;
    const pen = this.pen;
    pen.save();
    pen.beginPath();
    pen.rect(x, y, width, height);
    pen.clip();
    pen.clearRect(x, y, width, height);
    draw(pen, x, y, width, height);
    pen.restore();
    this.slots.set(key, slot);
    this.dirty = true;
    return slot;
  }

  /** Room for a frame of `count` cells: the arrays to fill, four bytes a cell each.
   *  slot: [place low, place high, 0, 0]; ink: [r, g, b, 255]; paper: [r, g, b, alpha]. */
  frame(count) {
    if (this.data.slot.length < count * 4) {
      this.data = { slot: new Uint8Array(count * 4), ink: new Uint8Array(count * 4), paper: new Uint8Array(count * 4) };
    }
    return this.data;
  }

  /** Paints the frame filled in with frame(): `columns` by `rows` cells, each `cellWidth` by
   *  `cellHeight` canvas pixels, starting from cell (`originX`, `originY`) at the top left. */
  draw({ columns, rows, cellWidth, cellHeight, originX = 0, originY = 0, scanLines = false, split = 0 }) {
    const gl = this.gl;
    const unit = (index, texture, width, height, pixels) => {
      gl.activeTexture(gl.TEXTURE0 + index);
      gl.bindTexture(gl.TEXTURE_2D, texture);
      if (pixels) gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, width, height, 0, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
    };
    gl.useProgram(this.program);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, this.textures[0]);
    if (this.dirty) {
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, this.atlas);
      this.dirty = false;
    }
    const count = columns * rows * 4;
    unit(1, this.textures[1], columns, rows, this.data.slot.subarray(0, count));
    unit(2, this.textures[2], columns, rows, this.data.ink.subarray(0, count));
    unit(3, this.textures[3], columns, rows, this.data.paper.subarray(0, count));
    const u = this.uniform;
    gl.uniform1i(u.atlas, 0);
    gl.uniform1i(u.slots, 1);
    gl.uniform1i(u.inks, 2);
    gl.uniform1i(u.papers, 3);
    gl.uniform2f(u.grid, columns, rows);
    gl.uniform2f(u.cellPixels, cellWidth, cellHeight);
    gl.uniform2f(u.origin, originX, originY);
    gl.uniform2f(u.atlasCell, this.cell[0], this.cell[1]);
    gl.uniform2f(u.atlasSize, this.atlas.width, this.atlas.height);
    gl.uniform1f(u.atlasColumns, this.columns);
    gl.uniform1f(u.canvasHeight, this.canvas.height);
    gl.uniform1f(u.scanLines, scanLines ? 1 : 0);
    gl.uniform1f(u.split, split);
    gl.viewport(0, 0, this.canvas.width, this.canvas.height);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }
}

window.CellPainter = CellPainter;
