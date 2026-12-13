// trend-3d's renderer on the graphics card: the same lighting (src/raster.rs in trend-3d) in
// the same order, written as a vertex and fragment shader. Colours are premultiplied so that
// see-through surfaces over a see-through background come back right.

struct Frame {
    right: vec4<f32>,       // xyz; w the basis's handedness (+1 or -1).
    up: vec4<f32>,
    forward: vec4<f32>,
    eye: vec4<f32>,         // xyz; w the near plane.
    lens: vec4<f32>,        // focal x, focal y, centre x, centre y.
    size: vec4<f32>,        // width, height, 0, 0.
    to_light: vec4<f32>,    // xyz; w exposure.
    light: vec4<f32>,       // linear colour times intensity; w environment strength.
    environment: vec4<f32>, // rotation sin, cos, Z-up (1) or Y-up (0), has an environment.
    base: vec4<f32>,        // linear base colour; w baked light strength.
    wire_fill: vec4<f32>,   // linear wireframe surface colour.
    edge: vec4<f32>,        // edge colour 0..255; w edge width.
    fog: vec4<f32>,         // colour 0..255; w on.
    fog_range: vec4<f32>,   // start, end, into background, 0.
    background_top: vec4<f32>,    // 0..255.
    background_bottom: vec4<f32>, // 0..255.
    // background kind (0 transparent, 1 solid, 2 gradient, 3 environment), blur, mode
    // (0 shaded, 1 shaded + edges, 2 wireframe), flat shading.
    options: vec4<f32>,
    // cull back faces, vertex lights, pass (0 solid, 1 see-through), has tangents.
    flags: vec4<f32>,
}

struct Material {
    color: vec4<f32>,       // linear.
    emissive: vec4<f32>,    // xyz; w normal scale.
    // metallic, roughness, occlusion strength, alpha test (0..1, or -1 for none).
    surface: vec4<f32>,
    // texture, normal, metallic-roughness, occlusion.
    textures: vec4<f32>,
    // emissive texture, unlit, pixelated, mipmaps.
    more: vec4<f32>,
    // alpha blend, translucent, normal green down, is a material at all.
    alpha: vec4<f32>,
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var radiance: texture_2d_array<f32>;
@group(0) @binding(2) var irradiance: texture_2d<f32>;
@group(0) @binding(3) var sky: sampler;

@group(1) @binding(0) var<uniform> material: Material;
@group(1) @binding(1) var base_texture: texture_2d<f32>;
@group(1) @binding(2) var normal_texture: texture_2d<f32>;
@group(1) @binding(3) var metal_texture: texture_2d<f32>;
@group(1) @binding(4) var occlusion_texture: texture_2d<f32>;
@group(1) @binding(5) var emissive_texture: texture_2d<f32>;
@group(1) @binding(6) var texels: sampler;

struct Corner {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tangent: vec4<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) color: vec4<f32>,  // linear own colour; a < 0 for none.
    @location(5) light: vec3<f32>,
    @location(6) face: vec3<f32>,   // the face's normal, unnormalized, world space.
}

struct Between {
    @builtin(position) clip: vec4<f32>,
    @location(0) view: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tangent: vec4<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) color: vec4<f32>,
    @location(5) light: vec3<f32>,
    @location(6) @interpolate(flat) face: vec3<f32>,
    @location(7) @interpolate(linear) corner: vec3<f32>,
    @location(8) @interpolate(flat) own: f32,
}

fn to_view(direction: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(dot(direction, frame.right.xyz), dot(direction, frame.up.xyz), dot(direction, frame.forward.xyz));
}

@vertex
fn vertex(corner: Corner, @builtin(vertex_index) index: u32) -> Between {
    var out: Between;
    let view = to_view(corner.position - frame.eye.xyz);
    out.view = view;
    out.clip = vec4<f32>(
        view.x * frame.lens.x / (frame.size.x * 0.5),
        view.y * frame.lens.y / (frame.size.y * 0.5),
        frame.eye.w,
        view.z,
    );
    out.normal = to_view(corner.normal);
    out.tangent = vec4<f32>(to_view(corner.tangent.xyz), corner.tangent.w);
    out.uv = corner.uv;
    out.color = corner.color;
    out.light = corner.light;
    // A direction's cross product turns over with a left-handed basis.
    out.face = to_view(corner.face) * frame.right.w;
    let which = index % 3u;
    out.corner = vec3<f32>(f32(which == 0u), f32(which == 1u), f32(which == 2u));
    out.own = select(0.0, 1.0, corner.color.a >= 0.0);
    return out;
}

// --- Colour ---

fn srgb_to_linear(value: f32) -> f32 {
    let v = clamp(value, 0.0, 255.0) / 255.0;
    if (v <= 0.04045) {
        return v / 12.92;
    }
    return pow((v + 0.055) / 1.055, 2.4);
}

fn tone_map(value: f32) -> f32 {
    let x = max(value, 0.0);
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), 0.0, 1.0);
}

// Linear light to sRGB, 0 to 255, after exposure and tone mapping.
fn output(linear: vec3<f32>) -> vec3<f32> {
    var out: vec3<f32>;
    for (var c = 0; c < 3; c++) {
        let v = min(tone_map(linear[c] * frame.to_light.w), 1.0);
        var encoded: f32;
        if (v <= 0.0031308) {
            encoded = v * 12.92;
        } else {
            encoded = 1.055 * pow(v, 1.0 / 2.4) - 0.055;
        }
        out[c] = clamp(round(encoded * 255.0), 0.0, 255.0);
    }
    return out;
}

// --- The surroundings ---

const PI: f32 = 3.14159265358979;

fn to_environment(view: vec3<f32>) -> vec3<f32> {
    var world = frame.right.xyz * view.x + frame.up.xyz * view.y + frame.forward.xyz * view.z;
    if (frame.environment.z > 0.5) {
        world = vec3<f32>(world.x, world.z, -world.y);
    }
    let s = frame.environment.x;
    let c = frame.environment.y;
    return vec3<f32>(world.x * c - world.z * s, world.y, world.x * s + world.z * c);
}

fn lat_long(direction: vec3<f32>) -> vec2<f32> {
    var d = direction;
    let length_ = length(d);
    if (length_ <= 0.0) {
        d = vec3<f32>(0.0, 1.0, 0.0);
    } else {
        d = d / length_;
    }
    return vec2<f32>(0.5 + atan2(d.x, -d.z) / (2.0 * PI), acos(clamp(d.y, -1.0, 1.0)) / PI);
}

fn ambient(normal: vec3<f32>) -> vec3<f32> {
    let direction = to_environment(normal);
    let strength = max(frame.light.w, 0.0);
    if (frame.environment.w > 0.5) {
        return textureSampleLevel(irradiance, sky, lat_long(direction), 0.0).rgb * strength;
    }
    let t = normalize(direction).y * 0.5 + 0.5;
    return vec3<f32>(0.06 + 0.16 * t, 0.06 + 0.16 * t, 0.065 + 0.18 * t) * strength;
}

fn reflection(direction: vec3<f32>, roughness: f32) -> vec3<f32> {
    if (frame.environment.w < 0.5) {
        return ambient(direction);
    }
    let strength = max(frame.light.w, 0.0);
    let uv = lat_long(to_environment(direction));
    let level = sqrt(clamp(roughness, 0.0, 1.0)) * 5.0;
    let lower = floor(level);
    let a = textureSampleLevel(radiance, sky, uv, i32(lower), 0.0).rgb;
    let b = textureSampleLevel(radiance, sky, uv, i32(min(lower + 1.0, 5.0)), 0.0).rgb;
    return mix(a, b, level - lower) * strength;
}

fn gradient(y: f32) -> vec3<f32> {
    let t = y / max(frame.size.y - 1.0, 1.0);
    return round(frame.background_top.rgb + (frame.background_bottom.rgb - frame.background_top.rgb) * t);
}

// The background at pixel (x, y), 0..255, and whether it is solid.
fn background(x: f32, y: f32) -> vec4<f32> {
    let kind = frame.options.x;
    if (kind < 0.5) {
        return vec4<f32>(0.0);
    }
    if (kind < 1.5) {
        return vec4<f32>(frame.background_top.rgb, 1.0);
    }
    if (kind < 2.5 || frame.environment.w < 0.5) {
        return vec4<f32>(gradient(y), 1.0);
    }
    let view = vec3<f32>((x + 0.5 - frame.lens.z) / frame.lens.x, -(y + 0.5 - frame.lens.w) / frame.lens.y, 1.0);
    return vec4<f32>(output(reflection(view, frame.options.y)), 1.0);
}

struct Pixel {
    @location(0) color: vec4<f32>,
}

@vertex
fn whole(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(corner * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn backdrop(@builtin(position) at: vec4<f32>) -> Pixel {
    let back = background(floor(at.x), floor(at.y));
    return Pixel(vec4<f32>(back.rgb / 255.0 * back.a, back.a));
}

// --- Surfaces ---

const BAYER = array<f32, 16>(
    0.03, 0.53, 0.16, 0.66, 0.78, 0.28, 0.91, 0.41, 0.22, 0.72, 0.09, 0.59, 0.97, 0.47, 0.84, 0.34,
);
const MIN_EDGE_PIXELS: f32 = 4.0;

// A texture's texel, 0..255 like trend-3d's, smaller copies used where a pixel covers many
// texels (only for materials that ask for it).
fn texel(t: texture_2d<f32>, uv: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>) -> vec4<f32> {
    if (material.more.w > 0.5) {
        // trend-3d reads half a level sharper than one texel a pixel.
        return textureSampleGrad(t, texels, uv, dx * 0.7071, dy * 0.7071) * 255.0;
    }
    return textureSampleLevel(t, texels, uv, 0.0) * 255.0;
}

@fragment
fn surface(in: Between) -> Pixel {
    // Everything that needs a neighbour is worked out first, while every pixel still runs.
    let dx = dpdx(in.uv);
    let dy = dpdy(in.uv);
    let gx = dpdx(in.corner);
    let gy = dpdy(in.corner);
    let wire = frame.options.z > 1.5;
    let is_material = material.alpha.w > 0.5 && !wire;
    let face = normalize(in.face);
    // In the fragment stage the position is the pixel's place on the screen.
    let px = floor(in.clip.x);
    let py = floor(in.clip.y);

    if (frame.flags.x > 0.5 && dot(face, in.view) >= 0.0) {
        discard;
    }

    // The colour: the corner's own times the material's, or the material's, or the default.
    var color = frame.base;
    if (wire) {
        color = frame.wire_fill;
    } else if (in.own > 0.5 && is_material) {
        color = in.color * material.color;
    } else if (in.own > 0.5) {
        color = in.color;
    } else if (is_material) {
        color = material.color;
    }

    // See-through parts.
    let see_through_pass = frame.flags.z > 0.5;
    var alpha = 1.0;
    let uses_alpha = is_material && (material.surface.w >= 0.0 || material.alpha.x > 0.5 || material.alpha.y > 0.5);
    if (uses_alpha) {
        alpha = color.a;
        if (material.textures.x > 0.5) {
            alpha *= textureSampleLevel(base_texture, texels, in.uv, 0.0).a;
        }
        if (material.alpha.y > 0.5) {
            if (see_through_pass) {
                if (alpha >= 0.996 || alpha <= 0.004) {
                    discard;
                }
            } else if (alpha < 0.996) {
                discard;
            }
        } else {
            var threshold = material.surface.w;
            if (material.alpha.x > 0.5) {
                threshold = BAYER[(u32(py) & 3u) * 4u + (u32(px) & 3u)];
            }
            if (alpha < threshold || see_through_pass) {
                discard;
            }
        }
    } else if (see_through_pass) {
        discard;
    }
    if (!uses_alpha || material.alpha.y < 0.5 || !see_through_pass) {
        alpha = 1.0;
    }

    // Lighting.
    var base = color.rgb;
    var metallic = 0.0;
    var roughness = 0.6;
    var occlusion = 1.0;
    var emissive = vec3<f32>(0.0);
    var lit: vec3<f32>;
    var unlit = false;
    if (is_material) {
        if (material.textures.x > 0.5) {
            let t = texel(base_texture, in.uv, dx, dy);
            base *= vec3<f32>(srgb_to_linear(t.r), srgb_to_linear(t.g), srgb_to_linear(t.b));
        }
        unlit = material.more.y > 0.5;
        metallic = material.surface.x;
        roughness = material.surface.y;
        if (material.textures.z > 0.5) {
            let t = texel(metal_texture, in.uv, dx, dy);
            roughness *= t.g / 255.0;
            metallic *= t.b / 255.0;
        }
        if (material.textures.w > 0.5) {
            let t = texel(occlusion_texture, in.uv, dx, dy);
            occlusion = 1.0 + material.surface.z * (t.r / 255.0 - 1.0);
        }
        emissive = material.emissive.xyz;
        if (material.more.x > 0.5) {
            let t = texel(emissive_texture, in.uv, dx, dy);
            emissive *= vec3<f32>(srgb_to_linear(t.r), srgb_to_linear(t.g), srgb_to_linear(t.b));
        }
    }
    if (unlit) {
        lit = output(base);
    } else {
        roughness = clamp(roughness, 0.03, 1.0);
        metallic = clamp(metallic, 0.0, 1.0);
        let position = in.view;
        var to_eye = vec3<f32>(0.0, 0.0, -1.0);
        if (length(position) > 0.0) {
            to_eye = normalize(-position);
        }
        var normal = face;
        let flat_ = frame.options.w > 0.5;
        if (!flat_ && length(in.normal) > 0.0) {
            normal = normalize(in.normal);
        }
        if (!flat_ && is_material && material.textures.y > 0.5 && frame.flags.w > 0.5) {
            let projected = in.tangent.xyz - normal * dot(normal, in.tangent.xyz);
            if (length(projected) > 0.0) {
                let tangent = normalize(projected);
                let handedness = select(1.0, -1.0, in.tangent.w < 0.0);
                let bitangent = cross(tangent, normal) * handedness;
                let t = texel(normal_texture, in.uv, dx, dy);
                var x = t.r / 127.5 - 1.0;
                var y = t.g / 127.5 - 1.0;
                let z = t.b / 127.5 - 1.0;
                if (material.alpha.z > 0.5) {
                    y = -y;
                }
                x *= material.emissive.w;
                y *= material.emissive.w;
                let bent = tangent * x + bitangent * y + normal * max(z, 0.0);
                if (length(bent) > 0.0) {
                    normal = normalize(bent);
                }
            }
        }
        if (dot(normal, to_eye) < 0.0) {
            normal = -normal;
        }
        let n_dot_v = max(dot(normal, to_eye), 1e-4);
        let f0 = vec3<f32>(0.04) + (base - vec3<f32>(0.04)) * metallic;
        let diffuse = base * (1.0 - metallic);
        var light = vec3<f32>(0.0);
        let to_light = frame.to_light.xyz;
        let n_dot_l = dot(normal, to_light);
        if (n_dot_l > 0.0) {
            var half_ = normal;
            if (length(to_light + to_eye) > 0.0) {
                half_ = normalize(to_light + to_eye);
            }
            let n_dot_h = max(dot(normal, half_), 0.0);
            let h_dot_v = max(dot(half_, to_eye), 0.0);
            let a = roughness * roughness;
            let shininess = clamp(2.0 / (a * a) - 2.0, 1.0, 4096.0);
            let distribution = (shininess + 2.0) / 8.0 * pow(n_dot_h, shininess);
            let fresnel = pow(1.0 - h_dot_v, 5.0);
            let specular = (f0 + (vec3<f32>(1.0) - f0) * fresnel) * distribution;
            light += (diffuse + specular) * n_dot_l * frame.light.rgb;
        }
        let soft = ambient(normal);
        let reflected = normal * (2.0 * n_dot_v) - to_eye;
        let mirror = reflection(reflected, roughness);
        let grazing = pow(1.0 - n_dot_v, 5.0);
        let fresnel = f0 + (max(vec3<f32>(1.0 - roughness), f0) - f0) * grazing;
        light += (diffuse * soft + fresnel * mirror) * occlusion + emissive;
        if (frame.flags.y > 0.5) {
            light += base * in.light * frame.base.w * occlusion;
        }
        lit = output(light);
    }

    // Fog between the surface and the eye.
    if (frame.fog.w > 0.5) {
        let distance = length(in.view);
        var amount = clamp((distance - frame.fog_range.x) / max(frame.fog_range.y - frame.fog_range.x, 1e-6), 0.0, 1.0);
        amount = amount * amount * (3.0 - 2.0 * amount);
        if (amount > 0.0) {
            var toward = frame.fog.rgb;
            if (frame.fog_range.z > 0.5) {
                toward = background(px, py).rgb;
            }
            lit += (toward - lit) * amount;
        }
    }

    // Edges: how close this pixel is to the nearest edge of its triangle, in pixels.
    if (frame.options.z > 0.5 && !see_through_pass) {
        let g0 = vec2<f32>(gx.x, gy.x);
        let g1 = vec2<f32>(gx.y, gy.y);
        let g2 = vec2<f32>(gx.z, gy.z);
        let twice_area = 1.0 / max(abs(g0.x * g1.y - g0.y * g1.x), 1e-12);
        var distance = 1e30;
        var gradients = array<vec2<f32>, 3>(g0, g1, g2);
        for (var i = 0; i < 3; i++) {
            let steep = length(gradients[i]);
            if (steep * twice_area >= MIN_EDGE_PIXELS && steep > 0.0) {
                distance = min(distance, in.corner[i] / steep);
            }
        }
        let coverage = floor(clamp(frame.edge.w * 0.5 - distance + 0.5, 0.0, 1.0) * 255.0) / 255.0;
        lit += (frame.edge.rgb - lit) * coverage;
    }
    let shown = floor(lit) / 255.0;
    return Pixel(vec4<f32>(shown * alpha, alpha));
}
