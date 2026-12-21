"""Local deterministic tour player.

Runs a reverse proxy in front of a local app and injects the SWARM overlay into
HTML responses. The overlay highlights the current step's target, waits for the
user's click/input, and advances without any model call.
"""

from __future__ import annotations

import gzip
import http.client
import json
import re
import sys
import webbrowser
import zlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlsplit

from .validate import load_valid_tour

ASSETS_DIR = Path(__file__).resolve().parent / "assets"
OVERLAY_PATH = ASSETS_DIR / "overlay.js"

HOP_BY_HOP = {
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
}
RESPONSE_STRIP = {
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
}
_HTML_BODY_CLOSE = re.compile(r"</body>", re.IGNORECASE)


def _json_for_script(data: dict) -> str:
    text = json.dumps(data, ensure_ascii=False, separators=(",", ":"))
    return (
        text.replace("&", "\\u0026")
        .replace("<", "\\u003c")
        .replace(">", "\\u003e")
        .replace("\u2028", "\\u2028")
        .replace("\u2029", "\\u2029")
    )


def _inject_overlay(html: str, tour_script_json: str) -> str:
    snippet = (
        "<script>window.__SWARM_TOUR__ = "
        + tour_script_json
        + ";</script>\n"
        + '<script src="/__swarm/overlay.js" defer></script>\n'
    )
    matches = list(_HTML_BODY_CLOSE.finditer(html))
    if not matches:
        return html + "\n" + snippet
    index = matches[-1].start()
    return html[:index] + snippet + html[index:]


class TourPlayerServer(ThreadingHTTPServer):
    """HTTP server that proxies one app origin and injects one tour."""

    daemon_threads = True
    allow_reuse_address = True

    def __init__(self, server_address, tour: dict, quiet: bool = True):
        self.tour = tour
        self.quiet = quiet
        super().__init__(server_address, TourHandler)

        parsed = urlsplit(tour["start"])
        self.scheme = parsed.scheme
        self.target_host = parsed.hostname or "127.0.0.1"
        self.target_port = parsed.port or (443 if parsed.scheme == "https" else 80)
        self.target_origin = f"{parsed.scheme}://{parsed.netloc}"
        self.start_path = parsed.path or "/"
        self.start_query = parsed.query
        self.overlay_js = OVERLAY_PATH.read_bytes()
        self.tour_script_json = _json_for_script(tour)

    @property
    def url(self) -> str:
        return f"http://127.0.0.1:{self.server_address[1]}/"

    def handle_error(self, request, client_address) -> None:
        exc = sys.exc_info()[1]
        if isinstance(exc, (ConnectionResetError, ConnectionAbortedError, BrokenPipeError)):
            return
        super().handle_error(request, client_address)


class TourHandler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    server_version = "SWARMTourPlayer/0.1"

    def log_message(self, format: str, *args) -> None:  # noqa: A002
        if not getattr(self.server, "quiet", True):
            super().log_message(format, *args)

    def do_GET(self) -> None:  # noqa: N802
        self._handle()

    def do_POST(self) -> None:  # noqa: N802
        self._handle()

    def _send_bytes(self, status: int, body: bytes, content_type: str, no_store: bool = False) -> None:
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        if no_store:
            self.send_header("Cache-Control", "no-store")
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)

    def _handle(self) -> None:
        parsed = urlsplit(self.path)
        path = parsed.path or "/"
        if path == "/__swarm/overlay.js":
            self._send_bytes(200, self.server.overlay_js, "application/javascript; charset=utf-8", no_store=True)
            return
        if path == "/__swarm/health":
            payload = json.dumps({"ok": True, "tour": self.server.tour["id"]}).encode("utf-8")
            self._send_bytes(200, payload, "application/json; charset=utf-8", no_store=True)
            return
        if path.startswith("/__swarm/"):
            self._send_bytes(404, b"not found\n", "text/plain; charset=utf-8")
            return
        try:
            self._proxy(parsed)
        except (OSError, http.client.HTTPException, ValueError) as exc:
            message = f"SWARM player could not reach {self.server.tour['start']}: {exc}\n"
            try:
                self._send_bytes(502, message.encode("utf-8", "replace"), "text/plain; charset=utf-8")
            except OSError:
                pass

    def _proxy(self, parsed) -> None:
        server: TourPlayerServer = self.server  # type: ignore[assignment]
        if (
            server.target_port == server.server_address[1]
            and server.target_host in ("127.0.0.1", "localhost", "::1")
        ):
            raise ValueError("tour.start points back at the player")
        path = parsed.path or "/"
        if path == "/":
            target_path = server.start_path
            target_query = server.start_query or parsed.query
        else:
            target_path = path
            target_query = parsed.query
        target_request = target_path + (("?" + target_query) if target_query else "")

        request_headers: dict[str, str] = {}
        for key, value in self.headers.items():
            if key.lower() in HOP_BY_HOP:
                continue
            request_headers[key] = value
        request_headers["Accept-Encoding"] = "identity"

        try:
            content_length = int(self.headers.get("Content-Length") or 0)
        except ValueError as exc:
            raise ValueError("invalid Content-Length header") from exc
        body = self.rfile.read(content_length) if content_length > 0 else None

        connection_class = http.client.HTTPSConnection if server.scheme == "https" else http.client.HTTPConnection
        connection = connection_class(server.target_host, server.target_port, timeout=30)
        try:
            connection.request(self.command, target_request, body=body, headers=request_headers)
            response = connection.getresponse()
            status = response.status
            reason = response.reason
            upstream_headers = response.getheaders()
            raw = response.read()
        finally:
            connection.close()

        content_type = ""
        content_encoding = ""
        for key, value in upstream_headers:
            lower = key.lower()
            if lower == "content-type":
                content_type = value.lower()
            elif lower == "content-encoding":
                content_encoding = value.lower()

        is_html = content_type.startswith("text/html") and bool(raw)
        injected = False
        if is_html:
            decoded = raw
            decompressed = False
            try:
                if content_encoding in ("gzip", "x-gzip"):
                    decoded = gzip.decompress(raw)
                    decompressed = True
                elif content_encoding == "deflate":
                    decoded = zlib.decompress(raw)
                    decompressed = True
            except (OSError, zlib.error):
                decoded = raw
            if decompressed or not content_encoding or content_encoding == "identity":
                text = decoded.decode("utf-8", "replace")
                raw = _inject_overlay(text, server.tour_script_json).encode("utf-8")
                injected = True

        out_headers: list[tuple[str, str]] = []
        for key, value in upstream_headers:
            lower = key.lower()
            if lower in RESPONSE_STRIP:
                continue
            if injected and lower in ("content-type", "content-encoding"):
                continue
            if lower == "location":
                if value.startswith(server.target_origin):
                    value = value[len(server.target_origin):] or "/"
            out_headers.append((key, value))
        if injected:
            out_headers.append(("Content-Type", "text/html; charset=utf-8"))

        self.send_response(status, reason)
        for key, value in out_headers:
            self.send_header(key, value)
        if status in (204, 304):
            self.send_header("Connection", "close")
            self.end_headers()
            self.close_connection = True
            return
        self.send_header("Content-Length", str(len(raw)))
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(raw)


def make_player_server(
    tour_path: str | Path,
    host: str = "127.0.0.1",
    port: int = 7777,
    quiet: bool = True,
) -> TourPlayerServer:
    tour = load_valid_tour(tour_path)
    return TourPlayerServer((host, port), tour, quiet=quiet)


def serve_tour(
    tour_path: str | Path,
    port: int = 7777,
    open_browser: bool = False,
    quiet: bool = True,
) -> None:
    server = make_player_server(tour_path, port=port, quiet=quiet)
    url = server.url
    print(f'SWARM player: "{server.tour["title"]}" ({len(server.tour["steps"])} steps)')
    print(f"Target: {server.tour['start']}")
    print(f"Open:   {url}")
    print("Press Ctrl+C to stop.")
    if open_browser:
        webbrowser.open(url)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        server.server_close()
