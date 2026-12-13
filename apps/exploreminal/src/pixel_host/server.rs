//! The pixel host's local HTTP server (127.0.0.1 only, one thread per request).
//!
//! GET /                     the viewer page
//! GET /pixel_host.js        its script (WebGL2 reconstruction)
//! GET /api/frame?after=N    waits up to 2 s for a frame newer than N. 204 if none; otherwise a u32 LE JSON
//!                           length, the JSON metadata (or {"seq":N,"idle":"..."} when there is no frame),
//!                           then `Surface::pixels()` as RGBA
//! GET /api/cpu              the CPU reconstruction of the current frame: 1600×960 RGBA, with its sequence
//!                           and time in the X-Seq / X-Cpu-Ms headers

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

use super::recon::CpuRecon;
use super::{DISPLAY, PixelSink, json_string};

const PAGE: &str = include_str!("web/pixel_host.html");
const SCRIPT: &str = include_str!("web/pixel_host.js");

/// Requests in flight at once; more are turned away.
const MAX_REQUESTS: usize = 16;

pub(super) fn serve(listener: TcpListener, sink: PixelSink, port: u16, key: String) {
    let key = std::sync::Arc::new(key);
    let busy = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    for stream in listener.incoming().flatten() {
        if busy.load(std::sync::atomic::Ordering::Relaxed) >= MAX_REQUESTS {
            continue;
        }
        let (sink, key, busy) = (
            sink.clone(),
            std::sync::Arc::clone(&key),
            std::sync::Arc::clone(&busy),
        );
        busy.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let _ = std::thread::Builder::new()
            .name("exploreminal-pixel-request".into())
            .spawn(move || {
                let _ = handle(stream, &sink, port, &key);
                busy.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
            });
    }
}

fn handle(stream: TcpStream, sink: &PixelSink, port: u16, key: &str) -> std::io::Result<()> {
    use std::io::Read;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    // A request is a few short lines; anything longer is not one of ours.
    let mut reader = BufReader::new(stream.try_clone()?.take(16 * 1024));
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let mut host = String::new();
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header)? == 0 || header == "\r\n" || header == "\n" {
            break;
        }
        if let Some((name, value)) = header.split_once(':')
            && name.trim().eq_ignore_ascii_case("host")
        {
            host = value.trim().to_owned();
        }
    }
    let mut out = stream;
    // Only the address ExploreMinal opened. A page that has had a name of its own pointed at
    // this machine (DNS rebinding) sends that name instead, and is turned away.
    if host != format!("127.0.0.1:{port}") && host != format!("localhost:{port}") {
        return respond(&mut out, "403 Forbidden", "text/plain", &[], b"forbidden");
    }
    let target = line.split_whitespace().nth(1).unwrap_or("/").to_owned();
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    let params: HashMap<&str, &str> = query
        .split('&')
        .filter_map(|kv| kv.split_once('='))
        .collect();
    if path.starts_with("/api/") && params.get("key") != Some(&key) {
        return respond(&mut out, "403 Forbidden", "text/plain", &[], b"forbidden");
    }
    match path {
        "/" | "/index.html" => respond(
            &mut out,
            "200 OK",
            "text/html; charset=utf-8",
            &[],
            PAGE.as_bytes(),
        ),
        "/pixel_host.js" => respond(
            &mut out,
            "200 OK",
            "text/javascript; charset=utf-8",
            &[],
            SCRIPT.as_bytes(),
        ),
        "/api/frame" => {
            let after = params
                .get("after")
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(0);
            let Some((seq, frame, status)) = sink.wait_newer(after, Duration::from_secs(2)) else {
                return respond(&mut out, "204 No Content", "text/plain", &[], b"");
            };
            let (meta, pixels): (String, &[u8]) = match &frame {
                Some(frame) => (frame.meta_json(), &frame.pixels),
                None => (
                    format!("{{\"seq\":{seq},\"idle\":{}}}", json_string(&status)),
                    &[],
                ),
            };
            let mut body = Vec::with_capacity(4 + meta.len() + pixels.len());
            body.extend_from_slice(&(meta.len() as u32).to_le_bytes());
            body.extend_from_slice(meta.as_bytes());
            body.extend_from_slice(pixels);
            respond(&mut out, "200 OK", "application/octet-stream", &[], &body)
        }
        "/api/cpu" => {
            let Some(frame) = sink.current() else {
                return respond(&mut out, "204 No Content", "text/plain", &[], b"");
            };
            let mut image = vec![0u8; DISPLAY.0 * DISPLAY.1 * 4];
            let started = Instant::now();
            CpuRecon::new(frame.place, frame.beta).run(&frame.pixels, &mut image);
            let ms = started.elapsed().as_secs_f64() * 1e3;
            let headers = [
                ("X-Seq", frame.seq.to_string()),
                ("X-Cpu-Ms", format!("{ms:.3}")),
            ];
            respond(
                &mut out,
                "200 OK",
                "application/octet-stream",
                &headers,
                &image,
            )
        }
        _ => respond(&mut out, "404 Not Found", "text/plain", &[], b"not found"),
    }
}

fn respond(
    out: &mut TcpStream,
    status: &str,
    kind: &str,
    extra: &[(&str, String)],
    body: &[u8],
) -> std::io::Result<()> {
    let mut head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n",
        body.len()
    );
    for (name, value) in extra {
        head.push_str(&format!(
            "{name}: {value}\r\nAccess-Control-Expose-Headers: {name}\r\n"
        ));
    }
    head.push_str("\r\n");
    out.write_all(head.as_bytes())?;
    out.write_all(body)?;
    out.flush()
}
