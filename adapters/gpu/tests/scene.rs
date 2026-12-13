//! The card's 3D renderer draws what trend-3d draws: the same scene, lit the same way. Pictures
//! are compared pixel by pixel with a small allowance, since the card rounds in its own way.

#![cfg(feature = "3d")]

use std::path::Path;
use std::sync::Arc;

use trend::{PixelAspect, PixelBuffer};
use trend_3d::{
    Background, Environment, EnvironmentPreset, Fog, Material, Mesh, ModelLimits, OrbitCamera,
    RenderMode, RenderStyle, Renderer, Shading, UpAxis,
};
use trend_gpu::{Gpu, GpuRenderer};

fn gpu() -> Option<Arc<Gpu>> {
    match Gpu::new() {
        Ok(gpu) => Some(gpu),
        Err(error) => {
            eprintln!("skipped: {error}");
            None
        }
    }
}

fn model(name: &str) -> Mesh {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../apps/exploreminal/test-media/models")
        .join(name);
    trend_3d::load(&path, ModelLimits::default()).expect("model loads")
}

/// How alike two pictures are: the share of pixels whose colour differs by more than `step`
/// in any channel, and the share where one shows something and the other does not.
fn compare(cpu: &PixelBuffer, gpu: &PixelBuffer, step: u8) -> (f32, f32) {
    let (a, b) = (cpu.view(), gpu.view());
    let (mut off, mut coverage, mut total) = (0, 0, 0);
    for y in 0..a.height() {
        for (p, q) in a
            .row(y)
            .unwrap()
            .as_chunks::<4>()
            .0
            .iter()
            .zip(b.row(y).unwrap().as_chunks::<4>().0)
        {
            total += 1;
            if (p[3] == 0) != (q[3] == 0) {
                coverage += 1;
            }
            if p.iter().zip(q).any(|(x, y)| x.abs_diff(*y) > step) {
                off += 1;
            }
        }
    }
    (off as f32 / total as f32, coverage as f32 / total as f32)
}

fn dump(name: &str, cpu: &PixelBuffer, gpu: &PixelBuffer) {
    let Some(folder) = std::env::var_os("TREND_GPU_DUMP") else {
        return;
    };
    let (w, h) = (cpu.view().width(), cpu.view().height());
    let mut out = format!("P6\n{} {}\n255\n", w * 2, h).into_bytes();
    for y in 0..h {
        for buffer in [cpu, gpu] {
            for pixel in buffer.view().row(y).unwrap().as_chunks::<4>().0 {
                out.extend_from_slice(&pixel[..3]);
            }
        }
    }
    std::fs::write(Path::new(&folder).join(format!("{name}.ppm")), out).unwrap();
}

fn check(
    gpu: &Arc<Gpu>,
    name: &str,
    mesh: &Mesh,
    camera: &OrbitCamera,
    style: &RenderStyle,
    size: (u32, u32),
    allowed: f32,
) {
    let aspect = PixelAspect {
        width: 1,
        height: 2,
    };
    let mut cpu = PixelBuffer::new(size.0, size.1).unwrap();
    Renderer::with_threads(4).render(mesh, camera, style, cpu.view_mut(), aspect);
    let mut card = PixelBuffer::new(size.0, size.1).unwrap();
    let mut renderer = GpuRenderer::new(Arc::clone(gpu));
    renderer.render(mesh, camera, style, card.view_mut(), aspect);
    assert!(
        !renderer.is_lost(),
        "{name}: the card gave up: {:?}",
        gpu.error()
    );
    dump(name, &cpu, &card);
    let (off, coverage) = compare(&cpu, &card, 12);
    eprintln!(
        "{name}: {:.2}% of pixels differ by more than 12, {:.2}% differ in coverage",
        off * 100.0,
        coverage * 100.0
    );
    assert!(
        off <= allowed,
        "{name}: {:.2}% of pixels differ",
        off * 100.0
    );
    assert!(
        coverage <= 0.02,
        "{name}: {:.2}% differ in coverage",
        coverage * 100.0
    );
}

#[test]
fn models_look_the_same_on_the_card() {
    let Some(gpu) = gpu() else { return };
    let size = (240, 140);
    for name in [
        "torus_knot.obj",
        "gear.stl",
        "sphere.ply",
        "pbr-showcase.glb",
    ] {
        let mut mesh = model(name);
        mesh.ensure_normals();
        let mut camera = OrbitCamera::framing_mesh(&mesh, UpAxis::Y).unwrap();
        camera.orbit(0.6, 0.3);
        let style = RenderStyle::default();
        // Edges of triangles land on slightly different pixels; most of the picture is shared.
        check(
            &gpu,
            &format!("{name} plain"),
            &mesh,
            &camera,
            &style,
            size,
            0.06,
        );
        let sky = RenderStyle {
            environment: Some(Arc::new(Environment::preset(EnvironmentPreset::Sky))),
            background: Background::Environment { blur: 0.2 },
            ..RenderStyle::default()
        };
        check(
            &gpu,
            &format!("{name} sky"),
            &mesh,
            &camera,
            &sky,
            size,
            0.08,
        );
    }
}

#[test]
fn styles_look_the_same_on_the_card() {
    let Some(gpu) = gpu() else { return };
    let mut mesh = model("torus_knot.obj");
    mesh.ensure_normals();
    let camera = OrbitCamera::framing_mesh(&mesh, UpAxis::Y).unwrap();
    let size = (200, 120);
    let cases: Vec<(&str, RenderStyle, f32)> = vec![
        (
            "flat",
            RenderStyle {
                shading: Shading::Flat,
                ..RenderStyle::default()
            },
            0.08,
        ),
        (
            "edges",
            RenderStyle {
                mode: RenderMode::ShadedEdges,
                ..RenderStyle::default()
            },
            0.15,
        ),
        (
            "wireframe",
            RenderStyle {
                mode: RenderMode::Wireframe,
                ..RenderStyle::default()
            },
            0.15,
        ),
        (
            "solid background",
            RenderStyle {
                background: Background::Solid([200, 40, 90]),
                ..RenderStyle::default()
            },
            0.06,
        ),
        (
            "see-through background",
            RenderStyle {
                background: Background::Transparent,
                ..RenderStyle::default()
            },
            0.06,
        ),
        (
            "fog",
            RenderStyle {
                fog: Some(Fog {
                    color: [90, 100, 120],
                    start: 1.0,
                    end: 6.0,
                    into_background: false,
                }),
                ..RenderStyle::default()
            },
            0.06,
        ),
        (
            "culled",
            RenderStyle {
                cull_back_faces: true,
                ..RenderStyle::default()
            },
            0.06,
        ),
    ];
    for (name, style, allowed) in cases {
        check(&gpu, name, &mesh, &camera, &style, size, allowed);
    }
}

#[test]
fn materials_look_the_same_on_the_card() {
    let Some(gpu) = gpu() else { return };
    let mut mesh = model("sphere.ply");
    mesh.ensure_normals();
    mesh.triangle_materials = vec![0; mesh.triangles.len()];
    let camera = OrbitCamera::framing_mesh(&mesh, UpAxis::Y).unwrap();
    let sky = Some(Arc::new(Environment::preset(EnvironmentPreset::Sunset)));
    for (name, material) in [
        (
            "gold",
            Material {
                color: [255, 200, 90, 255],
                metallic: 1.0,
                roughness: 0.25,
                ..Material::new("gold")
            },
        ),
        (
            "glow",
            Material {
                emissive: [0.0, 1.5, 0.4],
                ..Material::new("glow")
            },
        ),
        (
            "unlit",
            Material {
                color: [40, 180, 255, 255],
                unlit: true,
                ..Material::new("unlit")
            },
        ),
    ] {
        mesh.materials = vec![material];
        let style = RenderStyle {
            environment: sky.clone(),
            ..RenderStyle::default()
        };
        check(&gpu, name, &mesh, &camera, &style, (160, 100), 0.08);
    }
}

#[test]
fn updating_some_triangles_matches_sending_the_whole_mesh() {
    let Some(gpu) = gpu() else { return };
    // Two separate spheres; the second one moves, as a figure in a world would.
    let mut mesh = model("sphere.ply");
    mesh.ensure_normals();
    let (vertices, triangles) = (mesh.positions.len() as u32, mesh.triangles.len());
    let copy = mesh.clone();
    mesh.positions
        .extend(copy.positions.iter().map(|p| [p[0] + 2.5, p[1], p[2]]));
    mesh.triangles
        .extend(copy.triangles.iter().map(|t| t.map(|v| v + vertices)));
    mesh.corner_normals.extend_from_slice(&copy.corner_normals);
    mesh.vertex_colors.extend_from_slice(&copy.vertex_colors);
    mesh.uvs.extend_from_slice(&copy.uvs);
    let camera = OrbitCamera::framing_mesh(&mesh, UpAxis::Y).unwrap();
    let style = RenderStyle::default();
    let aspect = PixelAspect {
        width: 1,
        height: 1,
    };
    let mut renderer = GpuRenderer::new(Arc::clone(&gpu));
    let mut first = PixelBuffer::new(200, 120).unwrap();
    renderer.render(&mesh, &camera, &style, first.view_mut(), aspect);
    for point in &mut mesh.positions[vertices as usize..] {
        point[1] += 0.6;
    }
    renderer.update_triangles(&mesh, triangles..mesh.triangles.len());
    let mut updated = PixelBuffer::new(200, 120).unwrap();
    renderer.render(&mesh, &camera, &style, updated.view_mut(), aspect);
    let mut fresh = PixelBuffer::new(200, 120).unwrap();
    GpuRenderer::new(Arc::clone(&gpu)).render(&mesh, &camera, &style, fresh.view_mut(), aspect);
    assert_ne!(
        first.view().pixels(),
        updated.view().pixels(),
        "the sphere moved"
    );
    assert_eq!(updated.view().pixels(), fresh.view().pixels());
}
