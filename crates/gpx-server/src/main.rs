//! Tiny static file server for the GPX converter.
//! All assets are embedded in the binary; conversion runs in the browser.
//! Binds 0.0.0.0:$PORT (default 8080).

use tiny_http::{Header, Response, Server, StatusCode};

const INDEX_HTML: &str = include_str!("../assets/index.html");
const GLUE_JS: &str = include_str!("../assets/pkg/gpx_wasm.js");
const WASM: &[u8] = include_bytes!("../assets/pkg/gpx_wasm_bg.wasm");

fn main() {
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8080);
    let addr = format!("0.0.0.0:{port}");
    let server = Server::http(&addr).unwrap_or_else(|e| panic!("cannot bind {addr}: {e:?}"));
    println!("gpx-converter listening on http://{addr}");

    for request in server.incoming_requests() {
        let path = request.url().split('?').next().unwrap_or("/").to_string();
        let (status, content_type, body): (u16, &str, &[u8]) = match path.as_str() {
            "/" | "/index.html" => (200, "text/html; charset=utf-8", INDEX_HTML.as_bytes()),
            "/pkg/gpx_wasm.js" => (200, "text/javascript; charset=utf-8", GLUE_JS.as_bytes()),
            "/pkg/gpx_wasm_bg.wasm" => (200, "application/wasm", WASM),
            "/healthz" => (200, "text/plain", b"ok"),
            "/robots.txt" => (200, "text/plain", b"User-agent: *\nAllow: /\n"),
            _ => (404, "text/plain; charset=utf-8", b"404 Not Found"),
        };
        let response = Response::from_data(body.to_vec())
            .with_status_code(StatusCode(status))
            .with_header(
                Header::from_bytes(&b"Content-Type"[..], content_type.as_bytes()).unwrap(),
            )
            .with_header(
                Header::from_bytes(
                    &b"Cache-Control"[..],
                    if path == "/" || path == "/index.html" {
                        &b"no-cache"[..]
                    } else {
                        &b"public, max-age=86400"[..]
                    },
                )
                .unwrap(),
            );
        let _ = request.respond(response);
    }
}
