// Pixels into cells on the graphics card: one invocation a cell. Every rule here is the CPU
// encoders' own (trend/src/encode), in the same integer arithmetic, so the cells come out
// exactly the same; the tests compare the two on every kind of picture.

struct Params {
    columns: u32,     // Cells across.
    rows: u32,        // Cells down.
    width: u32,       // Pixels across.
    kind: u32,        // 0 half block, 1 quadrant, 2 sextant, 3 Braille, 4 density.
    decoder: u32,     // TRend's decoders: 0 RGBA, 1 BGRA, 2 RGBA no alpha, 3 BGRA no alpha,
                      // 4 RGBA premultiplied, 5 BGRA premultiplied.
    ramp: u32,        // Density: 0 ASCII, 1 shades.
    colored: u32,     // Density: whether cells take the pixel's colour.
    _pad: u32,
}

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read> pixels: array<u32>;
// glyph, foreground, background, 0. A colour is kind << 24 | red << 16 | green << 8 | blue,
// and kind 0 is the terminal's default.
@group(0) @binding(2) var<storage, read_write> cells: array<vec4<u32>>;

const DEFAULT: u32 = 0u;
const SPACE: u32 = 0x20u;

fn rgb(c: vec3<i32>) -> u32 {
    return (1u << 24u) | (u32(c.x) << 16u) | (u32(c.y) << 8u) | u32(c.z);
}

fn unpremultiply(channel: u32, alpha: u32) -> u32 {
    if (alpha == 255u) {
        return channel;
    }
    let c = min(channel, alpha);
    return (c * 255u + alpha / 2u) / alpha;
}

// Straight RGBA for the pixel at (x, y).
fn pixel(x: u32, y: u32) -> vec4<u32> {
    let p = pixels[y * params.width + x];
    let b0 = p & 255u;
    let b1 = (p >> 8u) & 255u;
    let b2 = (p >> 16u) & 255u;
    let a = p >> 24u;
    var c = vec3<u32>(b0, b1, b2);
    if (params.decoder % 2u == 1u) {
        c = vec3<u32>(b2, b1, b0);
    }
    if (params.decoder == 2u || params.decoder == 3u) {
        return vec4<u32>(c, 255u);
    }
    if (params.decoder >= 4u) {
        if (a == 0u) {
            return vec4<u32>(0u);
        }
        return vec4<u32>(unpremultiply(c.x, a), unpremultiply(c.y, a), unpremultiply(c.z, a), a);
    }
    return vec4<u32>(c, a);
}

fn write(index: u32, glyph: u32, foreground: u32, background: u32) {
    cells[index] = vec4<u32>(glyph, foreground, background, 0u);
}

// --- Half blocks and density: one or two pixels a cell. ---

fn half_block(index: u32, x: u32, y: u32) {
    let upper = pixel(x, y * 2u);
    let lower = pixel(x, y * 2u + 1u);
    let top = upper.w != 0u;
    let bottom = lower.w != 0u;
    if (top && bottom) {
        write(index, 0x2580u, rgb(vec3<i32>(upper.xyz)), rgb(vec3<i32>(lower.xyz)));
    } else if (top) {
        write(index, 0x2580u, rgb(vec3<i32>(upper.xyz)), DEFAULT);
    } else if (bottom) {
        write(index, 0x2584u, rgb(vec3<i32>(lower.xyz)), DEFAULT);
    } else {
        write(index, SPACE, DEFAULT, DEFAULT);
    }
}

const ASCII_RAMP = array<u32, 10>(0x20u, 0x2Eu, 0x3Au, 0x2Du, 0x3Du, 0x2Bu, 0x2Au, 0x23u, 0x25u, 0x40u);
const SHADE_RAMP = array<u32, 5>(0x20u, 0x2591u, 0x2592u, 0x2593u, 0x2588u);

fn density(index: u32, x: u32, y: u32) {
    let p = pixel(x, y);
    if (p.w == 0u) {
        write(index, SPACE, DEFAULT, DEFAULT);
        return;
    }
    let light = (p.x * 54u + p.y * 183u + p.z * 19u) / 256u;
    var glyph: u32;
    if (params.ramp == 1u) {
        glyph = SHADE_RAMP[light * 4u / 255u];
    } else {
        glyph = ASCII_RAMP[light * 9u / 255u];
    }
    var foreground = DEFAULT;
    if (params.colored != 0u) {
        foreground = rgb(vec3<i32>(p.xyz));
    }
    write(index, glyph, foreground, DEFAULT);
}

// --- Blocks of four, six or eight pixels, in two colours. ---

var<private> block: array<vec3<i32>, 8>;

fn mean(mask: u32, count: u32) -> vec3<i32> {
    var sums = vec3<i32>(0);
    var n = 0;
    for (var i = 0u; i < count; i++) {
        if (((mask >> i) & 1u) == 1u) {
            sums += block[i];
            n += 1;
        }
    }
    return (sums + vec3<i32>(n / 2)) / n;
}

fn uniform_block(count: u32) -> bool {
    for (var i = 1u; i < count; i++) {
        if (any(block[i] != block[0])) {
            return false;
        }
    }
    return true;
}

// Quadrant: every split tried, under the summed squared error against rounded means.
fn pair_error(first: u32, second: u32) -> i32 {
    let d = block[first] - block[second];
    let e = (d * d + (d & vec3<i32>(1))) >> vec3<u32>(1u);
    return e.x + e.y + e.z;
}

fn larger_error(mask: u32) -> i32 {
    let count = i32(countOneBits(mask));
    var sum = vec3<i32>(0);
    var squares = vec3<i32>(0);
    for (var i = 0u; i < 4u; i++) {
        if (((mask >> i) & 1u) == 1u) {
            sum += block[i];
            squares += block[i] * block[i];
        }
    }
    let m = (sum + vec3<i32>(count / 2)) / count;
    let e = squares - m * (2 * sum - count * m);
    return e.x + e.y + e.z;
}

// The chosen split: x mask, y foreground, z background.
fn fit_exact() -> vec3<u32> {
    if (uniform_block(4u)) {
        let c = rgb(block[0]);
        return vec3<u32>(0u, c, c);
    }
    var splits = array<i32, 7>(
        larger_error(14u),
        larger_error(13u),
        pair_error(0u, 1u) + pair_error(2u, 3u),
        larger_error(11u),
        pair_error(0u, 2u) + pair_error(1u, 3u),
        pair_error(1u, 2u) + pair_error(0u, 3u),
        larger_error(7u),
    );
    var best_mask = 0u;
    var best_error = larger_error(15u);
    for (var i = 0u; i < 7u; i++) {
        if (splits[i] < best_error) {
            best_error = splits[i];
            best_mask = i + 1u;
        }
    }
    if (best_mask == 0u) {
        let c = rgb(mean(15u, 4u));
        return vec3<u32>(0u, c, c);
    }
    return vec3<u32>(best_mask, rgb(mean(best_mask, 4u)), rgb(mean(best_mask ^ 15u, 4u)));
}

// Sextants and Braille: the split along the axis through two far-apart pixels. Its score
// needs 64 bits, kept here as (high, low).
fn score(sum: vec3<i32>, count: u32) -> vec2<u32> {
    let scales = array<u32, 9>(0u, 840u, 420u, 280u, 210u, 168u, 140u, 120u, 105u);
    let s = vec3<u32>(sum);
    let squared = s.x * s.x + s.y * s.y + s.z * s.z;
    let scale = scales[count];
    let low_part = (squared & 0xFFFFu) * scale;
    let high_part = (squared >> 16u) * scale;
    let shifted = high_part << 16u;
    let low = low_part + shifted;
    let carry = select(0u, 1u, low < low_part);
    return vec2<u32>((high_part >> 16u) + carry, low);
}

fn add64(a: vec2<u32>, b: vec2<u32>) -> vec2<u32> {
    let low = a.y + b.y;
    return vec2<u32>(a.x + b.x + select(0u, 1u, low < a.y), low);
}

fn greater(a: vec2<u32>, b: vec2<u32>) -> bool {
    return a.x > b.x || (a.x == b.x && a.y > b.y);
}

fn distance(a: vec3<i32>, b: vec3<i32>) -> i32 {
    let d = a - b;
    return d.x * d.x + d.y * d.y + d.z * d.z;
}

fn farthest_from(origin: u32, count: u32) -> vec2<i32> {
    var best = vec2<i32>(i32(origin), 0);
    for (var i = 0u; i < count; i++) {
        let d = distance(block[origin], block[i]);
        if (d > best.y) {
            best = vec2<i32>(i32(i), d);
        }
    }
    return best;
}

fn fit_projected(count: u32) -> vec3<u32> {
    let all = (1u << count) - 1u;
    if (uniform_block(count)) {
        let c = rgb(block[0]);
        return vec3<u32>(0u, c, c);
    }
    let first = u32(farthest_from(0u, count).x);
    let far = farthest_from(first, count);
    if (far.y == 0) {
        let c = rgb(block[0]);
        return vec3<u32>(0u, c, c);
    }
    let axis = block[u32(far.x)] - block[first];
    var total = vec3<i32>(0);
    var order: array<u32, 8>;
    var keys: array<i32, 8>;
    for (var i = 0u; i < count; i++) {
        total += block[i];
        let key = dot(block[i], axis);
        var position = i;
        while (position > 0u && keys[position - 1u] > key) {
            keys[position] = keys[position - 1u];
            order[position] = order[position - 1u];
            position -= 1u;
        }
        keys[position] = key;
        order[position] = i;
    }
    var best_score = score(total, count);
    var best_mask = 0u;
    var prefix = vec3<i32>(0);
    var mask = 0u;
    for (var n = 0u; n + 1u < count; n++) {
        let index = order[n];
        prefix += block[index];
        mask |= 1u << index;
        let candidate = add64(score(prefix, n + 1u), score(total - prefix, count - n - 1u));
        if (greater(candidate, best_score)) {
            best_score = candidate;
            best_mask = mask;
        }
    }
    if (best_mask == 0u) {
        let c = rgb(mean(all, count));
        return vec3<u32>(0u, c, c);
    }
    if (((best_mask >> (count - 1u)) & 1u) == 1u) {
        best_mask ^= all;
    }
    return vec3<u32>(best_mask, rgb(mean(best_mask, count)), rgb(mean(best_mask ^ all, count)));
}

const QUADRANTS = array<u32, 16>(
    0x20u, 0x2598u, 0x259Du, 0x2580u, 0x2596u, 0x258Cu, 0x259Eu, 0x259Bu,
    0x2597u, 0x259Au, 0x2590u, 0x259Cu, 0x2584u, 0x2599u, 0x259Fu, 0x2588u,
);

fn sextant_glyph(mask: u32) -> u32 {
    if (mask == 0u) { return SPACE; }
    if (mask == 21u) { return 0x258Cu; }
    if (mask == 42u) { return 0x2590u; }
    if (mask == 63u) { return 0x2588u; }
    let skipped = select(0u, 1u, mask > 21u) + select(0u, 1u, mask > 42u);
    return 0x1FB00u + mask - 1u - skipped;
}

const DOT_BITS = array<u32, 8>(0u, 3u, 1u, 4u, 2u, 5u, 6u, 7u);

fn braille_glyph(mask: u32) -> u32 {
    if (mask == 0u) { return SPACE; }
    var dots = 0u;
    for (var i = 0u; i < 8u; i++) {
        dots |= ((mask >> i) & 1u) << DOT_BITS[i];
    }
    return 0x2800u + dots;
}

fn glyph_for(mask: u32) -> u32 {
    switch params.kind {
        case 1u: { return QUADRANTS[mask]; }
        case 2u: { return sextant_glyph(mask); }
        default: { return braille_glyph(mask); }
    }
}

fn blocks(index: u32, x: u32, y: u32) {
    var down = 4u;
    if (params.kind == 1u) { down = 2u; } else if (params.kind == 2u) { down = 3u; }
    let count = down * 2u;
    let all = (1u << count) - 1u;
    var visible = 0u;
    for (var i = 0u; i < count; i++) {
        let p = pixel(x * 2u + i % 2u, y * down + i / 2u);
        block[i] = vec3<i32>(p.xyz);
        visible |= select(0u, 1u, p.w != 0u) << i;
    }
    if (visible == 0u) {
        write(index, SPACE, DEFAULT, DEFAULT);
        return;
    }
    if (visible != all) {
        write(index, glyph_for(visible), rgb(mean(visible, count)), DEFAULT);
        return;
    }
    var split: vec3<u32>;
    if (params.kind == 1u) {
        split = fit_exact();
    } else {
        split = fit_projected(count);
        // Braille: the smaller part is the dots.
        if (params.kind == 3u && countOneBits(split.x) > 4u) {
            split = vec3<u32>(split.x ^ 255u, split.z, split.y);
        }
    }
    write(index, glyph_for(split.x), split.y, split.z);
}

@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x + id.y * 65535u * 64u;
    if (index >= params.columns * params.rows) {
        return;
    }
    let x = index % params.columns;
    let y = index / params.columns;
    switch params.kind {
        case 0u: { half_block(index, x, y); }
        case 4u: { density(index, x, y); }
        default: { blocks(index, x, y); }
    }
}
