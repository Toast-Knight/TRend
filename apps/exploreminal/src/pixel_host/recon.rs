//! The pixel host's reconstruction, ported unchanged from `pixel-host-prototype`: footprint compensation
//! on TRend's subcell image (`Surface::pixels()`), then Catmull-Rom from the image rectangle on the subcell
//! grid (`source_mapping().content()`) onto the image rectangle on the display. This CPU path is the
//! reference and the fallback for the WebGL path in `web/pixel_host.js`.

/// Where the image lies on the subcell grid and on the display, per axis.
///
/// TRend rounds the image rectangle to whole subcells (`source_mapping().content()`), while the host fits
/// the same source to its display in whole pixels. Mapping one rectangle onto the other (and not the whole
/// subcell grid onto the whole display) is what places `pixels()` correctly.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Axis {
    /// Subcells [s0, s0 + sl) hold the image.
    pub s0: usize,
    pub sl: usize,
    /// Display pixels [d0, d0 + dl) show it.
    pub d0: usize,
    pub dl: usize,
    /// Whole subcell grid and whole display along this axis.
    pub stot: usize,
    pub dtot: usize,
}

impl Axis {
    /// Display pixels per subcell.
    pub fn m(self) -> f32 {
        self.dl as f32 / self.sl as f32
    }
    /// Continuous subcell coordinate of continuous display coordinate `x`.
    pub fn to_sub(self, x: f32) -> f32 {
        self.s0 as f32 + (x - self.d0 as f32) * self.sl as f32 / self.dl as f32
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub x: Axis,
    pub y: Axis,
}

/// The reconstruction's sharpening strength for one axis (stage 2's rule).
///
/// Subcells are box averages `m` display pixels wide; the display wants one-pixel box averages. The ratio
/// of the two box responses gives the 3-tap prefilter [−β, 1 + 2β, −β] with β(m) = (1 − 1/m²)/24 (derived,
/// no free parameter). The strength grows with q, source pixels per subcell: β = clamp(q, 1, 4) · β(m)
/// (the clamp was fitted in stage 2).
pub fn derived_beta(q: f32, m: f32) -> f32 {
    let base = if m <= 1.0 {
        0.0
    } else {
        (1.0 - 1.0 / (m * m)) / 24.0
    };
    q.clamp(1.0, 4.0) * base
}

/// β as the reconstruction applies it (1/1024 steps), so the CPU and GPU paths use identical values.
pub fn quantized_beta(beta: f32) -> f32 {
    (beta * 1024.0).round() / 1024.0
}

// ──────────────────────── subcells → display (CPU) ────────────────────────

/// Catmull-Rom weights for fractional offset `f` from tap 1 (taps at −1, 0, +1, +2).
pub fn catmull_rom(f: f32) -> [f32; 4] {
    let a = -0.5f32;
    let k = |x: f32| {
        let x = x.abs();
        if x <= 1.0 {
            (a + 2.0) * x * x * x - (a + 3.0) * x * x + 1.0
        } else if x < 2.0 {
            a * x * x * x - 5.0 * a * x * x + 8.0 * a * x - 4.0 * a
        } else {
            0.0
        }
    };
    [k(f + 1.0), k(f), k(1.0 - f), k(2.0 - f)]
}

/// Per display coordinate: the four subcell indices and Q14 weights (all zero outside the image).
struct Taps {
    idx: Vec<[u32; 4]>,
    w: Vec<[i16; 4]>,
}

fn taps(a: Axis) -> Taps {
    let (mut idx, mut w) = (Vec::with_capacity(a.dtot), Vec::with_capacity(a.dtot));
    let (lo, hi) = (a.s0 as i64, (a.s0 + a.sl) as i64 - 1);
    for d in 0..a.dtot {
        if d < a.d0 || d >= a.d0 + a.dl {
            idx.push([a.s0 as u32; 4]);
            w.push([0; 4]);
            continue;
        }
        let u = a.to_sub(d as f32 + 0.5) - 0.5;
        let i0 = u.floor();
        let wf = catmull_rom(u - i0);
        let i0 = i0 as i64;
        let mut wi = [0i32; 4];
        let mut ii = [0u32; 4];
        for k in 0..4 {
            ii[k] = (i0 - 1 + k as i64).clamp(lo, hi) as u32;
            wi[k] = (wf[k] * 256.0).round() as i32;
        }
        // Weights sum to exactly 256; the rounding error goes on the largest.
        let big = (0..4).max_by_key(|&k| wi[k]).unwrap();
        wi[big] += 256 - wi.iter().sum::<i32>();
        idx.push(ii);
        w.push(wi.map(|v| (v * 64) as i16));
    }
    Taps { idx, w }
}

/// The reference reconstruction: footprint-compensation prefilter on the subcell image, then separable
/// Catmull-Rom from the subcell rectangle onto the display rectangle. Fixed point (values × 32 in i16, so
/// overshoot up to ±800 levels never clips or wraps);
/// black outside the image.
pub struct CpuRecon {
    place: Placement,
    beta: (f32, f32),
    tx: Taps,
    ty: Taps,
    pre: Vec<i16>, // prefiltered subcells, RGB × 32, stot_x × stot_y
    hor: Vec<i16>, // horizontal pass, RGB × 32, dtot_x × stot_y
    line: Vec<u8>,
}

impl CpuRecon {
    pub fn new(place: Placement, beta: (f32, f32)) -> Self {
        let (sw, sh, dw) = (place.x.stot, place.y.stot, place.x.dtot);
        Self {
            place,
            beta: (quantized_beta(beta.0), quantized_beta(beta.1)),
            tx: taps(place.x),
            ty: taps(place.y),
            pre: vec![0; sw * sh * 3],
            hor: vec![0; dw * sh * 3],
            line: vec![0; dw * 3],
        }
    }

    pub fn beta(&self) -> (f32, f32) {
        self.beta
    }

    fn prefilter(&mut self, pixels: &[u8]) {
        let sw = self.place.x.stot;
        let (x0, x1) = (self.place.x.s0, self.place.x.s0 + self.place.x.sl);
        let (y0, y1) = (self.place.y.s0, self.place.y.s0 + self.place.y.sl);
        // RGBA8 → RGB × 32; black where TRend left no image (alpha 0).
        for (d, p) in self
            .pre
            .as_chunks_mut::<3>()
            .0
            .iter_mut()
            .zip(pixels.as_chunks::<4>().0)
        {
            let on = (p[3] != 0) as i16;
            d[0] = p[0] as i16 * 32 * on;
            d[1] = p[1] as i16 * 32 * on;
            d[2] = p[2] as i16 * 32 * on;
        }
        let (bx, by) = (
            (self.beta.0 * 1024.0).round() as i32,
            (self.beta.1 * 1024.0).round() as i32,
        );
        let clamp = |v: i32| v.clamp(-800 * 32, 800 * 32) as i16;
        // Horizontal [−β, 1 + 2β, −β], edges clamped to the image.
        if bx != 0 && x1 - x0 >= 2 {
            let n = x1 - x0;
            for y in y0..y1 {
                let row = &mut self.pre[(y * sw + x0) * 3..(y * sw + x1) * 3];
                let mut prev = [row[0], row[1], row[2]];
                for x in 0..n {
                    for c in 0..3 {
                        let v = row[x * 3 + c] as i32;
                        let r = row[(x + 1).min(n - 1) * 3 + c] as i32;
                        let l = prev[c] as i32;
                        prev[c] = row[x * 3 + c];
                        row[x * 3 + c] = clamp(v + ((bx * (2 * v - l - r)) >> 10));
                    }
                }
            }
        }
        // Vertical, on the horizontally filtered image.
        if by != 0 && y1 - y0 >= 2 {
            let w3 = (x1 - x0) * 3;
            let mut prev = self.pre[(y0 * sw + x0) * 3..][..w3].to_vec();
            let mut cur = vec![0i16; w3];
            let mut next = vec![0i16; w3];
            for y in y0..y1 {
                cur.copy_from_slice(&self.pre[(y * sw + x0) * 3..][..w3]);
                next.copy_from_slice(&self.pre[((y + 1).min(y1 - 1) * sw + x0) * 3..][..w3]);
                let dst = &mut self.pre[(y * sw + x0) * 3..][..w3];
                for j in 0..w3 {
                    let v = cur[j] as i32;
                    dst[j] = clamp(v + ((by * (2 * v - prev[j] as i32 - next[j] as i32)) >> 10));
                }
                std::mem::swap(&mut prev, &mut cur);
            }
        }
    }

    /// `pixels` is `surface.pixels()` (RGBA, stot_x × stot_y); `out` is RGBA, dtot_x × dtot_y.
    pub fn run(&mut self, pixels: &[u8], out: &mut [u8]) {
        let (sw, dw, dh) = (self.place.x.stot, self.place.x.dtot, self.place.y.dtot);
        assert_eq!(pixels.len(), sw * self.place.y.stot * 4);
        assert_eq!(out.len(), dw * dh * 4);
        self.prefilter(pixels);
        // Multiply-high (one SIMD instruction per lane). It truncates, losing half a unit per term on average,
        // so each 4-term sum adds 2 back.
        let mh = |a: i16, b: i16| ((a as i32 * b as i32) >> 16) as i16;
        // Horizontal pass, image rows only (the vertical taps never read other rows).
        let (y0, y1) = (self.place.y.s0, self.place.y.s0 + self.place.y.sl);
        for y in y0..y1 {
            let row = &self.pre[y * sw * 3..][..sw * 3];
            let h = &mut self.hor[y * dw * 3..][..dw * 3];
            for ((hx, idx), w) in h
                .as_chunks_mut::<3>()
                .0
                .iter_mut()
                .zip(&self.tx.idx)
                .zip(&self.tx.w)
            {
                let mut acc = [2i16; 3];
                for k in 0..4 {
                    let p = &row[idx[k] as usize * 3..][..3];
                    acc[0] = acc[0].wrapping_add(mh(p[0], w[k]));
                    acc[1] = acc[1].wrapping_add(mh(p[1], w[k]));
                    acc[2] = acc[2].wrapping_add(mh(p[2], w[k]));
                }
                // mh gives value × 8; store value × 32.
                hx[0] = acc[0] << 2;
                hx[1] = acc[1] << 2;
                hx[2] = acc[2] << 2;
            }
        }
        // Vertical pass.
        for y in 0..dh {
            let (idx, w) = (&self.ty.idx[y], &self.ty.w[y]);
            let o = &mut out[y * dw * 4..(y + 1) * dw * 4];
            if w.iter().all(|&v| v == 0) {
                for p in o.as_chunks_mut::<4>().0 {
                    p.copy_from_slice(&[0, 0, 0, 255]);
                }
                continue;
            }
            let r: [&[i16]; 4] =
                std::array::from_fn(|k| &self.hor[idx[k] as usize * dw * 3..][..dw * 3]);
            for ((((l, &a0), &a1), &a2), &a3) in
                self.line.iter_mut().zip(r[0]).zip(r[1]).zip(r[2]).zip(r[3])
            {
                let a = mh(a0, w[0])
                    .wrapping_add(mh(a1, w[1]))
                    .wrapping_add(mh(a2, w[2]))
                    .wrapping_add(mh(a3, w[3]))
                    .wrapping_add(2 + 4)
                    >> 3;
                *l = a.clamp(0, 255) as u8;
            }
            for (p, l) in o
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(self.line.as_chunks::<3>().0)
            {
                p.copy_from_slice(&[l[0], l[1], l[2], 255]);
            }
        }
    }
}
