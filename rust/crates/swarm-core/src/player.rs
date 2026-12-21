//! Local tour player: an HTTP reverse proxy that injects the SWARM overlay into
//! HTML responses so the browser-side guide runs deterministically, with no
//! model calls between steps.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use flate2::read::{GzDecoder, ZlibDecoder};
use thiserror::Error;

use crate::tour::Tour;
use crate::url::{parse_url, UrlParts};
use crate::validate::load_valid_tour;

const OVERLAY_JS: &str = include_str!("../../../../swarm/assets/overlay.js");

const HOP_BY_HOP: &[&str] = &[
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailers",
    "transfer-encoding",
    "upgrade",
    "host",
    "content-length",
    "accept-encoding",
];

const RESPONSE_STRIP: &[&str] = &[
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailers",
    "transfer-encoding",
    "upgrade",
    "content-length",
    "server",
    "date",
    "content-security-policy",
    "content-security-policy-report-only",
    "x-frame-options",
];

#[derive(Debug, Error)]
pub enum PlayerError {
    #[error("invalid tour: {0}")]
    InvalidTour(String),
    #[error("tour.start must use http:// for the Rust player (https is not supported yet)")]
    HttpsUnsupported,
    #[error("tour.start must point at a local host (localhost, 127.0.0.1, ::1)")]
    NonLocal,
    #[error("could not bind 127.0.0.1:{port}: {source}")]
    Bind {
        port: u16,
        #[source]
        source: std::io::Error,
    },
}

/// Handle to a running tour player. Dropping it stops the listener thread.
pub struct RunningTour {
    pub url: String,
    pub port: u16,
    pub tour: Tour,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl RunningTour {
    pub fn shutdown(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for RunningTour {
    fn drop(&mut self) {
        self.shutdown();
    }
}

struct PlayerState {
    tour_id: String,
    target: UrlParts,
    target_origin: String,
    script_json: String,
    local_port: u16,
}

pub fn start_tour_server(tour: Tour, port: u16) -> Result<RunningTour, PlayerError> {
    let target = parse_url(&tour.start).map_err(PlayerError::InvalidTour)?;
    if target.scheme != "http" {
        return Err(PlayerError::HttpsUnsupported);
    }
    if !target.is_local() {
        return Err(PlayerError::NonLocal);
    }

    let listener = TcpListener::bind(("127.0.0.1", port)).map_err(|source| PlayerError::Bind {
        port,
        source,
    })?;
    listener.set_nonblocking(true).map_err(|source| PlayerError::Bind {
        port,
        source,
    })?;
    let local_port = listener
        .local_addr()
        .map_err(|source| PlayerError::Bind {
            port,
            source,
        })?
        .port();

    let state = Arc::new(PlayerState {
        tour_id: tour.id.clone(),
        target_origin: target.origin(),
        target,
        script_json: json_for_script(&tour),
        local_port,
    });

    let stop = Arc::new(AtomicBool::new(false));
    let thread_stop = stop.clone();
    let thread_state = state.clone();
    let handle = thread::spawn(move || {
        while !thread_stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let state = thread_state.clone();
                    thread::spawn(move || {
                        let _ = serve_connection(stream, &state);
                    });
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(8));
                }
                Err(_) => thread::sleep(Duration::from_millis(25)),
            }
        }
    });

    Ok(RunningTour {
        url: format!("http://127.0.0.1:{local_port}/"),
        port: local_port,
        tour,
        stop,
        handle: Some(handle),
    })
}

pub fn load_and_start_tour(path: &Path, port: u16) -> Result<RunningTour, PlayerError> {
    let tour = load_valid_tour(path).map_err(|errors| PlayerError::InvalidTour(errors.join("; ")))?;
    start_tour_server(tour, port)
}

fn json_for_script(tour: &Tour) -> String {
    serde_json::to_string(tour)
        .unwrap_or_else(|_| "{}".to_string())
        .replace('&', "\\u0026")
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
}

fn inject_overlay(html: &str, script_json: &str) -> String {
    let snippet = format!(
        "<script>window.__SWARM_TOUR__ = {script_json};</script>\n<script src=\"/__swarm/overlay.js\" defer></script>\n"
    );
    let lower = html.to_ascii_lowercase();
    if let Some(index) = lower.rfind("</body>") {
        let mut output = String::with_capacity(html.len() + snippet.len());
        output.push_str(&html[..index]);
        output.push_str(&snippet);
        output.push_str(&html[index..]);
        output
    } else {
        format!("{html}\n{snippet}")
    }
}

fn decode_html_body(body: &[u8], encoding: &str) -> Option<String> {
    let decoded = match encoding.to_ascii_lowercase().as_str() {
        "" | "identity" => body.to_vec(),
        "gzip" | "x-gzip" => {
            let mut out = Vec::new();
            GzDecoder::new(body).read_to_end(&mut out).ok()?;
            out
        }
        "deflate" => {
            let mut out = Vec::new();
            ZlibDecoder::new(body).read_to_end(&mut out).ok()?;
            out
        }
        _ => return None,
    };
    Some(String::from_utf8_lossy(&decoded).into_owned())
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn read_head(stream: &mut TcpStream, max_bytes: usize) -> Result<(Vec<u8>, Vec<u8>), String> {
    let mut buffer = Vec::with_capacity(8192);
    let mut chunk = [0u8; 4096];
    loop {
        if let Some(index) = find_subslice(&buffer, b"\r\n\r\n") {
            let leftover = buffer.split_off(index + 4);
            return Ok((buffer, leftover));
        }
        if buffer.len() > max_bytes {
            return Err("HTTP head too large".to_string());
        }
        let read = stream
            .read(&mut chunk)
            .map_err(|error| format!("read failed: {error}"))?;
        if read == 0 {
            return Err("connection closed before the HTTP head was complete".to_string());
        }
        buffer.extend_from_slice(&chunk[..read]);
    }
}

fn header_value<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn parse_headers(head: &str) -> Vec<(String, String)> {
    head.split("\r\n")
        .skip(1)
        .filter_map(|line| {
            let (name, value) = line.split_once(':')?;
            Some((name.trim().to_string(), value.trim().to_string()))
        })
        .collect()
}

struct HttpRequest {
    method: String,
    target: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

fn read_request(stream: &mut TcpStream) -> Result<HttpRequest, String> {
    let (head, leftover) = read_head(stream, 128 * 1024)?;
    let head_text = String::from_utf8_lossy(&head);
    let mut lines = head_text.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_ascii_uppercase();
    let target = parts.next().unwrap_or("").to_string();
    if method.is_empty() || target.is_empty() {
        return Err("bad request line".to_string());
    }
    let headers = parse_headers(&head_text);

    let content_length = header_value(&headers, "content-length")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0);
    if content_length > 16 * 1024 * 1024 {
        return Err("request body too large".to_string());
    }
    let mut body = leftover;
    while body.len() < content_length {
        let mut chunk = [0u8; 4096];
        let read = stream
            .read(&mut chunk)
            .map_err(|error| format!("read body failed: {error}"))?;
        if read == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..read]);
    }
    body.truncate(content_length);

    Ok(HttpRequest {
        method,
        target,
        headers,
        body,
    })
}

struct HttpResponse {
    status: u16,
    reason: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

fn decode_chunked(mut data: &[u8]) -> Result<Vec<u8>, String> {
    let mut output = Vec::new();
    loop {
        let line_end = find_subslice(data, b"\r\n").ok_or("truncated chunk header")?;
        let line = String::from_utf8_lossy(&data[..line_end]);
        let size_text = line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_text, 16).map_err(|_| "invalid chunk size")?;
        data = &data[line_end + 2..];
        if size == 0 {
            break;
        }
        if data.len() < size + 2 {
            return Err("truncated chunk body".to_string());
        }
        output.extend_from_slice(&data[..size]);
        data = &data[size + 2..];
    }
    Ok(output)
}

fn read_upstream_response(stream: &mut TcpStream) -> Result<HttpResponse, String> {
    let (head, leftover) = read_head(stream, 256 * 1024)?;
    let head_text = String::from_utf8_lossy(&head);
    let status_line = head_text.split("\r\n").next().unwrap_or("");
    let mut parts = status_line.splitn(3, ' ');
    let _version = parts.next().unwrap_or("");
    let status = parts
        .next()
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| format!("bad upstream status line: {status_line:?}"))?;
    let reason = parts.next().unwrap_or("").to_string();
    let headers = parse_headers(&head_text);

    let content_length = header_value(&headers, "content-length")
        .and_then(|value| value.parse::<usize>().ok());
    let chunked = header_value(&headers, "transfer-encoding")
        .map(|value| value.to_ascii_lowercase().contains("chunked"))
        .unwrap_or(false);

    let mut body = leftover;
    if chunked {
        // Connection: close was requested; read until upstream closes, then unframe.
        let mut rest = Vec::new();
        stream
            .read_to_end(&mut rest)
            .map_err(|error| format!("read upstream body failed: {error}"))?;
        body.extend_from_slice(&rest);
        body = decode_chunked(&body).map_err(|error| format!("chunked response: {error}"))?;
    } else if let Some(length) = content_length {
        while body.len() < length {
            let mut chunk = [0u8; 8192];
            let read = stream
                .read(&mut chunk)
                .map_err(|error| format!("read upstream body failed: {error}"))?;
            if read == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..read]);
        }
        body.truncate(length);
    } else {
        stream
            .read_to_end(&mut body)
            .map_err(|error| format!("read upstream body failed: {error}"))?;
    }

    Ok(HttpResponse {
        status,
        reason,
        headers,
        body,
    })
}

fn write_response(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    headers: &[(String, String)],
    body: &[u8],
) -> std::io::Result<()> {
    let mut head = format!("HTTP/1.1 {status} {reason}\r\n");
    for (name, value) in headers {
        head.push_str(name);
        head.push_str(": ");
        head.push_str(value);
        head.push_str("\r\n");
    }
    head.push_str(&format!("Content-Length: {}\r\n", body.len()));
    head.push_str("Connection: close\r\n\r\n");
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

fn simple_response(
    status: u16,
    reason: &str,
    content_type: &str,
    body: &[u8],
    no_store: bool,
) -> HttpResponse {
    let mut headers = vec![("Content-Type".to_string(), content_type.to_string())];
    if no_store {
        headers.push(("Cache-Control".to_string(), "no-store".to_string()));
    }
    HttpResponse {
        status,
        reason: reason.to_string(),
        headers,
        body: body.to_vec(),
    }
}

fn split_target(target: &str) -> (String, String) {
    let without_fragment = target.split('#').next().unwrap_or(target);
    match without_fragment.split_once('?') {
        Some((path, query)) => (
            if path.is_empty() { "/".to_string() } else { path.to_string() },
            query.to_string(),
        ),
        None => (
            if without_fragment.is_empty() {
                "/".to_string()
            } else {
                without_fragment.to_string()
            },
            String::new(),
        ),
    }
}

fn host_header(target: &UrlParts) -> String {
    let default_port = if target.scheme == "https" { 443 } else { 80 };
    let host = if target.host.contains(':') {
        format!("[{}]", target.host)
    } else {
        target.host.clone()
    };
    if target.port == default_port {
        host
    } else {
        format!("{host}:{}", target.port)
    }
}

fn proxy_request(
    request: &HttpRequest,
    path: &str,
    query: &str,
    state: &PlayerState,
) -> Result<HttpResponse, String> {
    if state.target.port == state.local_port && state.target.is_local() {
        return Err("tour.start points back at the player".to_string());
    }

    let (upstream_path, upstream_query) = if path == "/" {
        let start_path = if state.target.path.is_empty() {
            "/"
        } else {
            state.target.path.as_str()
        };
        let chosen_query = if state.target.query.is_empty() {
            query
        } else {
            state.target.query.as_str()
        };
        (start_path, chosen_query)
    } else {
        (path, query)
    };
    let mut target_uri = upstream_path.to_string();
    if !upstream_query.is_empty() {
        target_uri.push('?');
        target_uri.push_str(upstream_query);
    }

    let mut head = format!("{} {} HTTP/1.1\r\n", request.method, target_uri);
    for (name, value) in &request.headers {
        if HOP_BY_HOP.contains(&name.to_ascii_lowercase().as_str()) {
            continue;
        }
        head.push_str(name);
        head.push_str(": ");
        head.push_str(value);
        head.push_str("\r\n");
    }
    head.push_str(&format!("Host: {}\r\n", host_header(&state.target)));
    head.push_str("Accept-Encoding: identity\r\n");
    head.push_str("Connection: close\r\n");
    if request.method == "POST" {
        head.push_str(&format!("Content-Length: {}\r\n", request.body.len()));
    }
    head.push_str("\r\n");

    let mut upstream = TcpStream::connect((state.target.host.as_str(), state.target.port))
        .map_err(|error| format!("connect failed: {error}"))?;
    let _ = upstream.set_read_timeout(Some(Duration::from_secs(20)));
    let _ = upstream.set_write_timeout(Some(Duration::from_secs(20)));
    upstream
        .write_all(head.as_bytes())
        .and_then(|_| upstream.write_all(&request.body))
        .and_then(|_| upstream.flush())
        .map_err(|error| format!("send failed: {error}"))?;

    let response = read_upstream_response(&mut upstream)?;
    let content_type = header_value(&response.headers, "content-type")
        .unwrap_or("")
        .to_ascii_lowercase();
    let content_encoding = header_value(&response.headers, "content-encoding")
        .unwrap_or("")
        .to_string();
    let is_html = content_type.starts_with("text/html") && !response.body.is_empty();

    let mut body = response.body;
    let mut injected = false;
    if is_html {
        if let Some(html) = decode_html_body(&body, &content_encoding) {
            body = inject_overlay(&html, &state.script_json).into_bytes();
            injected = true;
        }
    }

    let mut out_headers: Vec<(String, String)> = Vec::new();
    for (name, value) in &response.headers {
        let lower = name.to_ascii_lowercase();
        if RESPONSE_STRIP.contains(&lower.as_str()) {
            continue;
        }
        if injected && (lower == "content-type" || lower == "content-encoding") {
            continue;
        }
        if lower == "location" && value.starts_with(&state.target_origin) {
            let rewritten = &value[state.target_origin.len()..];
            out_headers.push((
                name.clone(),
                if rewritten.is_empty() {
                    "/".to_string()
                } else {
                    rewritten.to_string()
                },
            ));
            continue;
        }
        out_headers.push((name.clone(), value.clone()));
    }
    if injected {
        out_headers.push((
            "Content-Type".to_string(),
            "text/html; charset=utf-8".to_string(),
        ));
    }

    Ok(HttpResponse {
        status: response.status,
        reason: response.reason,
        headers: out_headers,
        body,
    })
}

fn serve_connection(mut stream: TcpStream, state: &PlayerState) -> std::io::Result<()> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(20)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(20)));

    let request = match read_request(&mut stream) {
        Ok(request) => request,
        Err(_) => {
            let body = b"bad request\n";
            return write_response(
                &mut stream,
                400,
                "Bad Request",
                &[("Content-Type".to_string(), "text/plain; charset=utf-8".to_string())],
                body,
            );
        }
    };

    if request.method != "GET" && request.method != "POST" {
        return write_response(
            &mut stream,
            405,
            "Method Not Allowed",
            &[
                ("Allow".to_string(), "GET, POST".to_string()),
                ("Content-Type".to_string(), "text/plain; charset=utf-8".to_string()),
            ],
            b"method not allowed\n",
        );
    }

    let (path, query) = split_target(&request.target);

    if path == "/__swarm/overlay.js" {
        let response = simple_response(
            200,
            "OK",
            "application/javascript; charset=utf-8",
            OVERLAY_JS.as_bytes(),
            true,
        );
        return write_response(&mut stream, response.status, &response.reason, &response.headers, &response.body);
    }
    if path == "/__swarm/health" {
        let payload = serde_json::json!({ "ok": true, "tour": state.tour_id }).to_string();
        let response = simple_response(
            200,
            "OK",
            "application/json; charset=utf-8",
            payload.as_bytes(),
            true,
        );
        return write_response(&mut stream, response.status, &response.reason, &response.headers, &response.body);
    }
    if path.starts_with("/__swarm/") {
        let response = simple_response(
            404,
            "Not Found",
            "text/plain; charset=utf-8",
            b"not found\n",
            false,
        );
        return write_response(&mut stream, response.status, &response.reason, &response.headers, &response.body);
    }

    match proxy_request(&request, &path, &query, state) {
        Ok(response) => {
            write_response(&mut stream, response.status, &response.reason, &response.headers, &response.body)
        }
        Err(error) => {
            let body = format!("SWARM player could not reach {}: {error}\n", state.target_origin);
            write_response(
                &mut stream,
                502,
                "Bad Gateway",
                &[("Content-Type".to_string(), "text/plain; charset=utf-8".to_string())],
                body.as_bytes(),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tour::{Expect, TourStep};
    use std::sync::atomic::AtomicUsize;
    use std::sync::atomic::Ordering as AtomicOrdering;

    fn sample_tour(start: String) -> Tour {
        Tour {
            version: "1".into(),
            id: "demo-tour".into(),
            title: "Demo tour".into(),
            start,
            steps: vec![TourStep {
                id: Some("go".into()),
                target: "#go".into(),
                hint: "Click go.".into(),
                expect: Expect::Click,
            }],
        }
    }

    fn read_all(stream: &mut TcpStream) -> Vec<u8> {
        let mut data = Vec::new();
        stream.read_to_end(&mut data).unwrap();
        data
    }

    fn http_raw(port: u16, request: &str) -> String {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        String::from_utf8_lossy(&read_all(&mut stream)).into_owned()
    }

    fn start_upstream() -> (u16, Arc<AtomicUsize>) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let count = Arc::new(AtomicUsize::new(0));
        let thread_count = count.clone();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                thread_count.fetch_add(1, AtomicOrdering::SeqCst);
                let mut stream = stream;
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let Ok((head, leftover)) = read_head(&mut stream, 128 * 1024) else {
                    continue;
                };
                let head_text = String::from_utf8_lossy(&head).to_string();
                let headers = parse_headers(&head_text);
                let content_length = header_value(&headers, "content-length")
                    .and_then(|value| value.parse::<usize>().ok())
                    .unwrap_or(0);
                let mut body = leftover;
                while body.len() < content_length {
                    let mut chunk = [0u8; 1024];
                    let Ok(read) = stream.read(&mut chunk) else { break };
                    if read == 0 {
                        break;
                    }
                    body.extend_from_slice(&chunk[..read]);
                }
                let request_line = head_text.split("\r\n").next().unwrap_or("");
                let target = request_line.split_whitespace().nth(1).unwrap_or("/");
                let (status, reason, response_headers, response_body): (u16, &str, Vec<(String, String)>, Vec<u8>) =
                    if target == "/" {
                        (
                            200,
                            "OK",
                            vec![
                                ("Content-Type".into(), "text/html; charset=utf-8".into()),
                                ("X-Frame-Options".into(), "DENY".into()),
                                ("Content-Security-Policy".into(), "default-src 'self'".into()),
                            ],
                            b"<!doctype html><html><body><h1>Home</h1><a id=\"go\" href=\"/next\">Go</a></body></html>".to_vec(),
                        )
                    } else if target == "/next" {
                        (
                            200,
                            "OK",
                            vec![("Content-Type".into(), "text/html; charset=utf-8".into())],
                            b"<!doctype html><html><body><p id=\"done\">Done</p></body></html>".to_vec(),
                        )
                    } else if target == "/style.css" {
                        (
                            200,
                            "OK",
                            vec![("Content-Type".into(), "text/css; charset=utf-8".into())],
                            b"body { color: red; }".to_vec(),
                        )
                    } else if target == "/old" {
                        (
                            302,
                            "Found",
                            vec![(
                                "Location".into(),
                                format!("http://127.0.0.1:{port}/next"),
                            )],
                            Vec::new(),
                        )
                    } else if target == "/gzip" {
                        let mut encoder = flate2::write::GzEncoder::new(
                            Vec::new(),
                            flate2::Compression::default(),
                        );
                        encoder
                            .write_all(b"<html><body><p id=\"g\">Gzip content</p></body></html>")
                            .unwrap();
                        let compressed = encoder.finish().unwrap();
                        (
                            200,
                            "OK",
                            vec![
                                ("Content-Type".into(), "text/html; charset=utf-8".into()),
                                ("Content-Encoding".into(), "gzip".into()),
                            ],
                            compressed,
                        )
                    } else if target == "/echo" {
                        let body_text = String::from_utf8_lossy(&body).to_string();
                        let cookie = header_value(&headers, "cookie").unwrap_or("").to_string();
                        let payload = format!(
                            "{{\"method\":\"{}\",\"body\":\"{}\",\"cookie\":\"{}\"}}",
                            request_line.split_whitespace().next().unwrap_or(""),
                            body_text.replace('"', "'"),
                            cookie.replace('"', "'")
                        );
                        (
                            200,
                            "OK",
                            vec![("Content-Type".into(), "application/json; charset=utf-8".into())],
                            payload.into_bytes(),
                        )
                    } else {
                        (
                            404,
                            "Not Found",
                            vec![("Content-Type".into(), "text/html; charset=utf-8".into())],
                            b"<html><body>missing</body></html>".to_vec(),
                        )
                    };
                let mut response = format!("HTTP/1.1 {status} {reason}\r\n");
                for (name, value) in &response_headers {
                    response.push_str(&format!("{name}: {value}\r\n"));
                }
                response.push_str(&format!(
                    "Content-Length: {}\r\nConnection: close\r\n\r\n",
                    response_body.len()
                ));
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.write_all(&response_body);
                let _ = stream.flush();
            }
        });
        (port, count)
    }

    #[test]
    fn proxy_injects_overlay_and_filters_headers() {
        let (upstream_port, _) = start_upstream();
        let tour = sample_tour(format!("http://127.0.0.1:{upstream_port}/"));
        let running = start_tour_server(tour, 0).unwrap();

        let raw = http_raw(
            running.port,
            "GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
        );
        let lower = raw.to_ascii_lowercase();
        assert!(raw.starts_with("HTTP/1.1 200 OK"), "{raw}");
        assert!(raw.contains("window.__SWARM_TOUR__ = {"), "{raw}");
        assert!(raw.contains("/__swarm/overlay.js"), "{raw}");
        assert!(raw.contains("<h1>Home</h1>"), "{raw}");
        assert!(!lower.contains("x-frame-options"), "{raw}");
        assert!(!lower.contains("content-security-policy"), "{raw}");
        assert!(raw.contains("/__swarm/overlay.js"));
    }

    #[test]
    fn overlay_asset_health_and_passthrough() {
        let (upstream_port, _) = start_upstream();
        let tour = sample_tour(format!("http://127.0.0.1:{upstream_port}/"));
        let running = start_tour_server(tour, 0).unwrap();

        let raw = http_raw(
            running.port,
            "GET /__swarm/overlay.js HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
        );
        assert!(raw.contains("swarm-tour-root"));
        assert!(raw.contains("data-swarm-next"));
        assert!(raw.to_ascii_lowercase().contains("cache-control: no-store"));

        let raw = http_raw(
            running.port,
            "GET /__swarm/health HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
        );
        assert!(raw.contains("\"ok\":true"));
        assert!(raw.contains("\"tour\":\"demo-tour\""));

        let raw = http_raw(
            running.port,
            "GET /style.css HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
        );
        assert!(raw.ends_with("body { color: red; }"), "{raw}");
        assert!(!raw.contains("__SWARM_TOUR__"));
    }

    #[test]
    fn redirects_are_rewritten_and_gzip_is_injected() {
        let (upstream_port, _) = start_upstream();
        let tour = sample_tour(format!("http://127.0.0.1:{upstream_port}/"));
        let running = start_tour_server(tour, 0).unwrap();

        let raw = http_raw(
            running.port,
            "GET /old HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
        );
        assert!(raw.starts_with("HTTP/1.1 302 Found"), "{raw}");
        assert!(raw.contains("Location: /next\r\n"), "{raw}");

        let raw = http_raw(
            running.port,
            "GET /next HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
        );
        assert!(raw.contains("Done"));
        assert!(raw.contains("__SWARM_TOUR__"));

        let raw = http_raw(
            running.port,
            "GET /gzip HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
        );
        assert!(raw.contains("Gzip content"), "{raw}");
        assert!(raw.contains("__SWARM_TOUR__"), "{raw}");
        assert!(!raw.to_ascii_lowercase().contains("content-encoding"));
    }

    #[test]
    fn posts_forward_body_and_cookie() {
        let (upstream_port, _) = start_upstream();
        let tour = sample_tour(format!("http://127.0.0.1:{upstream_port}/"));
        let running = start_tour_server(tour, 0).unwrap();

        let raw = http_raw(
            running.port,
            "POST /echo HTTP/1.1\r\nHost: x\r\nContent-Type: application/x-www-form-urlencoded\r\nCookie: demo=1\r\nContent-Length: 7\r\nConnection: close\r\n\r\na=1&b=2",
        );
        assert!(raw.starts_with("HTTP/1.1 200 OK"), "{raw}");
        assert!(raw.contains("\"method\":\"POST\""), "{raw}");
        assert!(raw.contains("\"body\":\"a=1&b=2\""), "{raw}");
        assert!(raw.contains("\"cookie\":\"demo=1\""), "{raw}");
    }

    #[test]
    fn script_breakout_is_escaped() {
        let tour = Tour {
            version: "1".into(),
            id: "escape".into(),
            title: "Escape </script><script>alert(1)</script>".into(),
            start: "http://127.0.0.1:1/".into(),
            steps: vec![TourStep {
                id: None,
                target: "#x".into(),
                hint: "X.".into(),
                expect: Expect::Click,
            }],
        };
        let script = json_for_script(&tour);
        assert!(!script.contains("</script><script>alert(1)"));
        assert!(script.contains("\\u003c/script\\u003e\\u003cscript\\u003ealert(1)"));
    }

    #[test]
    fn https_tour_is_rejected_for_now() {
        let tour = sample_tour("https://localhost:8443/".into());
        let error = match start_tour_server(tour, 0) {
            Err(error) => error,
            Ok(_) => panic!("https tours must be rejected by the Rust player"),
        };
        assert!(matches!(error, PlayerError::HttpsUnsupported));
    }
}
