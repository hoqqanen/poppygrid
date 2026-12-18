//! Tiny static server: `/` -> viewer/index.html, `/data/*` -> the data directory.

use anyhow::{anyhow, Result};
use std::path::{Component, Path, PathBuf};

const EMBEDDED_VIEWER: &str = include_str!("../viewer/index.html");

fn content_type(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript",
        "css" => "text/css",
        "json" => "application/json",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        _ => "application/octet-stream",
    }
}

fn safe_join(root: &Path, rel: &str) -> Option<PathBuf> {
    let rel = Path::new(rel);
    if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
        return None;
    }
    Some(root.join(rel))
}

pub fn run(data: &Path, port: u16) -> Result<()> {
    let server = tiny_http::Server::http(("127.0.0.1", port)).map_err(|e| anyhow!("bind: {e}"))?;
    println!("viewer at http://127.0.0.1:{port}/  (data: {})", data.display());
    for req in server.incoming_requests() {
        let url = req.url().split('?').next().unwrap_or("/").to_string();
        let resp = if url == "/" || url == "/index.html" {
            // Prefer the on-disk viewer so edits show up without a rebuild.
            let html = std::fs::read_to_string("viewer/index.html").unwrap_or_else(|_| EMBEDDED_VIEWER.to_string());
            tiny_http::Response::from_data(html.into_bytes())
                .with_header(tiny_http::Header::from_bytes("Content-Type", "text/html; charset=utf-8").unwrap())
        } else if let Some(rel) = url.strip_prefix("/data/") {
            match safe_join(data, rel).and_then(|p| std::fs::read(&p).ok().map(|b| (p, b))) {
                Some((p, bytes)) => tiny_http::Response::from_data(bytes)
                    .with_header(tiny_http::Header::from_bytes("Content-Type", content_type(&p)).unwrap())
                    .with_header(tiny_http::Header::from_bytes("Cache-Control", "no-cache").unwrap()),
                None => tiny_http::Response::from_string("not found").with_status_code(404),
            }
        } else {
            tiny_http::Response::from_string("not found").with_status_code(404)
        };
        let _ = req.respond(resp);
    }
    Ok(())
}
