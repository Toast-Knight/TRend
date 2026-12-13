// A picture fitted to the surface on the graphics card: one invocation an output pixel, the
// same samples as trend's ImageSource (src/scale.rs). Where each output column and row reads
// from is worked out on the CPU, exactly, into a table; this only reads and blends.
//
// The one sample this cannot give exactly in 32 bits is bilinear over pixels that are not all
// opaque. It raises `fallback` instead, and the frame is made on the CPU.

struct Params {
    width: u32,         // Output pixels across.
    height: u32,        // Output pixels down.
    source_width: u32,  // Source pixels across.
    mode: u32,          // 0 nearest, 1 bilinear, 2 area.
    decoder: u32,       // As in encode.wgsl.
    has_background: u32,
    background: u32,    // red << 16 | green << 8 | blue.
    _pad: u32,
}

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read> source: array<u32>;
// Eight numbers a column, then eight a row: inside, nearest, low, high, fraction, box start,
// box end, 0.
@group(0) @binding(2) var<storage, read> table: array<u32>;
@group(0) @binding(3) var<storage, read_write> scaled: array<u32>;
@group(0) @binding(4) var<storage, read_write> fallback: array<atomic<u32>>;

fn unpremultiply(channel: u32, alpha: u32) -> u32 {
    if (alpha == 255u) {
        return channel;
    }
    let c = min(channel, alpha);
    return (c * 255u + alpha / 2u) / alpha;
}

fn pixel(x: u32, y: u32) -> vec4<u32> {
    let p = source[y * params.source_width + x];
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

fn pack(c: vec4<u32>) -> u32 {
    return c.x | (c.y << 8u) | (c.z << 16u) | (c.w << 24u);
}

fn background() -> vec3<u32> {
    return vec3<u32>((params.background >> 16u) & 255u, (params.background >> 8u) & 255u, params.background & 255u);
}

fn interpolate(left: u32, right: u32, fraction: u32) -> u32 {
    return (left * (65536u - fraction) + right * fraction + 32768u) >> 16u;
}

@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x + id.y * 65535u * 64u;
    if (index >= params.width * params.height) {
        return;
    }
    let x = index % params.width;
    let y = index / params.width;
    let column = x * 8u;
    let row = (params.width + y) * 8u;
    if (table[column] == 0u || table[row] == 0u) {
        scaled[index] = 0u;
        return;
    }
    if (params.mode == 0u) {
        let p = pixel(table[column + 1u], table[row + 1u]);
        if (p.w == 0u) {
            if (params.has_background != 0u) {
                scaled[index] = pack(vec4<u32>(background(), 255u));
            } else {
                scaled[index] = 0u;
            }
            return;
        }
        if (params.has_background != 0u) {
            let under = background();
            let mixed = (p.xyz * p.w + under * (255u - p.w) + vec3<u32>(127u)) / 255u;
            scaled[index] = pack(vec4<u32>(mixed, 255u));
        } else {
            scaled[index] = pack(p);
        }
        return;
    }
    if (params.mode == 1u) {
        let low_x = table[column + 2u];
        let high_x = table[column + 3u];
        let fx = table[column + 4u];
        let low_y = table[row + 2u];
        let high_y = table[row + 3u];
        let fy = table[row + 4u];
        let top_left = pixel(low_x, low_y);
        let top_right = pixel(high_x, low_y);
        let bottom_left = pixel(low_x, high_y);
        let bottom_right = pixel(high_x, high_y);
        if ((top_left.w & top_right.w & bottom_left.w & bottom_right.w) != 255u) {
            atomicStore(&fallback[0], 1u);
            scaled[index] = 0u;
            return;
        }
        var out = vec4<u32>(0u, 0u, 0u, 255u);
        for (var c = 0u; c < 3u; c++) {
            let top = interpolate(top_left[c], top_right[c], fx);
            let bottom = interpolate(bottom_left[c], bottom_right[c], fx);
            out[c] = interpolate(top, bottom, fy);
        }
        scaled[index] = pack(out);
        return;
    }
    // Area: the box of source pixels under this one, weighted by alpha.
    var sum = vec3<u32>(0u);
    var alpha = 0u;
    var weight = 0u;
    for (var sy = table[row + 5u]; sy < table[row + 6u]; sy++) {
        for (var sx = table[column + 5u]; sx < table[column + 6u]; sx++) {
            let p = pixel(sx, sy);
            sum += p.xyz * p.w;
            alpha += p.w;
            weight += 1u;
        }
    }
    if (weight == 0u) {
        scaled[index] = 0u;
        return;
    }
    if (params.has_background != 0u) {
        let maximum = 255u * weight;
        let inverse = maximum - alpha;
        let c = (sum + background() * inverse + vec3<u32>(maximum / 2u)) / maximum;
        scaled[index] = pack(vec4<u32>(c, 255u));
        return;
    }
    if (alpha == 0u) {
        scaled[index] = 0u;
        return;
    }
    let c = (sum + vec3<u32>(alpha / 2u)) / alpha;
    let coverage = clamp((alpha + weight / 2u) / weight, 1u, 255u);
    scaled[index] = pack(vec4<u32>(c, coverage));
}
