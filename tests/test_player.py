"""Tests for the local tour player (reverse proxy + overlay injection)."""

from __future__ import annotations

import contextlib
import gzip
import http.client
import json
import socket
import tempfile
import threading
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlsplit

from swarm.player import TourPlayerServer, make_player_server


def _send(handler: BaseHTTPRequestHandler, status: int, body: bytes, content_type: str, headers=None) -> None:
    handler.send_response(status)
    handler.send_header("Content-Type", content_type)
    handler.send_header("Content-Length", str(len(body)))
    for key, value in headers or []:
        handler.send_header(key, value)
    handler.end_headers()
    if handler.command != "HEAD":
        handler.wfile.write(body)


class DummyApp(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, format: str, *args) -> None:  # noqa: A002
        pass

    def do_GET(self) -> None:  # noqa: N802
        path = urlsplit(self.path).path
        if path == "/":
            html = '<!doctype html><html><body><h1>Home</h1><a id="go" href="/next">Go</a></body></html>'
            _send(
                self,
                200,
                html.encode("utf-8"),
                "text/html; charset=utf-8",
                [("X-Frame-Options", "DENY"), ("Content-Security-Policy", "default-src 'self'")],
            )
        elif path == "/no-body":
            _send(self, 200, b"<html><p id='fragment'>No body tag</p></html>", "text/html; charset=utf-8")
        elif path == "/next":
            _send(self, 200, b"<!doctype html><html><body><p id='done'>Done</p></body></html>", "text/html; charset=utf-8")
        elif path == "/style.css":
            _send(self, 200, b"body { color: red; }", "text/css; charset=utf-8")
        elif path == "/old":
            port = self.server.server_address[1]
            _send(
                self,
                302,
                b"",
                "text/html; charset=utf-8",
                [("Location", f"http://127.0.0.1:{port}/next")],
            )
        elif path == "/gzip":
            raw = b"<html><body><p id='g'>Gzip content</p></body></html>"
            _send(
                self,
                200,
                gzip.compress(raw),
                "text/html; charset=utf-8",
                [("Content-Encoding", "gzip")],
            )
        elif path == "/cookie":
            _send(
                self,
                200,
                b"<html><body><p>Cookie set</p></body></html>",
                "text/html; charset=utf-8",
                [("Set-Cookie", "demo=1; Path=/; HttpOnly")],
            )
        else:
            _send(self, 404, b"<html><body><p>missing</p></body></html>", "text/html; charset=utf-8")

    def do_POST(self) -> None:  # noqa: N802
        length = int(self.headers.get("Content-Length") or 0)
        body = self.rfile.read(length).decode("utf-8", "replace") if length else ""
        payload = json.dumps(
            {
                "method": self.command,
                "body": body,
                "cookie": self.headers.get("Cookie", ""),
                "content_type": self.headers.get("Content-Type", ""),
            }
        ).encode("utf-8")
        _send(self, 200, payload, "application/json; charset=utf-8")


class DummyServer(ThreadingHTTPServer):
    daemon_threads = True
    allow_reuse_address = True


@contextlib.contextmanager
def serving(server):
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        yield server
    finally:
        server.shutdown()
        server.server_close()
        thread.join(timeout=5)


def request(port: int, method: str, path: str, body=None, headers=None):
    connection = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
    try:
        connection.request(method, path, body=body, headers=headers or {})
        response = connection.getresponse()
        payload = response.read()
        return response.status, response.getheaders(), payload
    finally:
        connection.close()


def header_values(headers, name: str) -> list[str]:
    return [value for key, value in headers if key.lower() == name.lower()]


class PlayerProxyTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.upstream = DummyServer(("127.0.0.1", 0), DummyApp)
        cls.upstream_port = cls.upstream.server_address[1]
        cls.upstream_thread = threading.Thread(target=cls.upstream.serve_forever, daemon=True)
        cls.upstream_thread.start()

        cls.tmp = tempfile.TemporaryDirectory()
        cls.tour = {
            "version": "1",
            "id": "demo-tour",
            "title": "Demo tour",
            "start": f"http://127.0.0.1:{cls.upstream_port}/",
            "steps": [
                {"target": "#go", "hint": "Click Go.", "expect": "click"},
                {"target": "#done", "hint": "Done.", "expect": "observe"},
            ],
        }
        cls.tour_file = Path(cls.tmp.name) / "tour.json"
        cls.tour_file.write_text(json.dumps(cls.tour), encoding="utf-8")
        cls.player = make_player_server(cls.tour_file, port=0, quiet=True)
        cls.player_thread = threading.Thread(target=cls.player.serve_forever, daemon=True)
        cls.player_thread.start()
        cls.port = cls.player.server_address[1]

    @classmethod
    def tearDownClass(cls):
        for server in (cls.player, cls.upstream):
            server.shutdown()
            server.server_close()
        cls.player_thread.join(timeout=5)
        cls.upstream_thread.join(timeout=5)
        cls.tmp.cleanup()

    def _extra_player(self, **tour_overrides):
        tour = dict(self.tour)
        tour.update(tour_overrides)
        return TourPlayerServer(("127.0.0.1", 0), tour, quiet=True)

    def test_root_is_proxied_with_overlay_injected(self):
        status, headers, body = request(self.port, "GET", "/")
        text = body.decode("utf-8")
        self.assertEqual(status, 200)
        self.assertIn("<h1>Home</h1>", text)
        self.assertIn("window.__SWARM_TOUR__ = {", text)
        self.assertIn('"id":"demo-tour"', text)
        self.assertIn('/__swarm/overlay.js', text)
        self.assertIn("</body>", text)
        self.assertEqual(header_values(headers, "X-Frame-Options"), [])
        self.assertEqual(header_values(headers, "Content-Security-Policy"), [])
        self.assertIn("text/html", header_values(headers, "Content-Type")[0])

    def test_overlay_asset_and_health(self):
        status, headers, body = request(self.port, "GET", "/__swarm/overlay.js")
        text = body.decode("utf-8")
        self.assertEqual(status, 200)
        self.assertIn("application/javascript", header_values(headers, "Content-Type")[0])
        self.assertIn("no-store", header_values(headers, "Cache-Control")[0])
        self.assertIn("swarm-tour-root", text)
        self.assertIn("data-swarm-next", text)

        status, headers, body = request(self.port, "GET", "/__swarm/health")
        self.assertEqual(status, 200)
        self.assertEqual(json.loads(body), {"ok": True, "tour": "demo-tour"})

        status, _, _ = request(self.port, "GET", "/__swarm/unknown")
        self.assertEqual(status, 404)

    def test_non_html_is_passed_through(self):
        status, headers, body = request(self.port, "GET", "/style.css")
        self.assertEqual(status, 200)
        self.assertEqual(body, b"body { color: red; }")
        self.assertEqual(header_values(headers, "Content-Type"), ["text/css; charset=utf-8"])
        self.assertNotIn(b"__SWARM_TOUR__", body)

    def test_html_without_body_closing_tag_gets_injection_appended(self):
        status, _, body = request(self.port, "GET", "/no-body")
        text = body.decode("utf-8")
        self.assertEqual(status, 200)
        self.assertIn("No body tag", text)
        self.assertGreater(text.index("__SWARM_TOUR__"), text.index("</html>"))

    def test_absolute_target_redirect_is_rewritten(self):
        status, headers, _ = request(self.port, "GET", "/old")
        self.assertEqual(status, 302)
        self.assertEqual(header_values(headers, "Location"), ["/next"])

        status, _, body = request(self.port, "GET", "/next")
        self.assertEqual(status, 200)
        self.assertIn("Done", body.decode("utf-8"))
        self.assertIn("__SWARM_TOUR__", body.decode("utf-8"))

    def test_gzip_html_is_decompressed_and_injected(self):
        status, headers, body = request(self.port, "GET", "/gzip")
        text = body.decode("utf-8")
        self.assertEqual(status, 200)
        self.assertEqual(header_values(headers, "Content-Encoding"), [])
        self.assertIn("Gzip content", text)
        self.assertIn("__SWARM_TOUR__", text)

    def test_cookies_are_forwarded_from_upstream(self):
        status, headers, _ = request(self.port, "GET", "/cookie")
        self.assertEqual(status, 200)
        self.assertIn("demo=1; Path=/; HttpOnly", header_values(headers, "Set-Cookie"))

    def test_post_body_and_cookie_are_forwarded(self):
        status, headers, body = request(
            self.port,
            "POST",
            "/echo",
            body="a=1&b=two",
            headers={"Content-Type": "application/x-www-form-urlencoded", "Cookie": "demo=1"},
        )
        self.assertEqual(status, 200)
        self.assertIn("application/json", header_values(headers, "Content-Type")[0])
        payload = json.loads(body)
        self.assertEqual(payload["method"], "POST")
        self.assertEqual(payload["body"], "a=1&b=two")
        self.assertEqual(payload["cookie"], "demo=1")
        self.assertEqual(payload["content_type"], "application/x-www-form-urlencoded")

    def test_script_breakout_in_tour_data_is_escaped(self):
        tour = dict(self.tour)
        tour["id"] = "escape"
        tour["title"] = "Escape </script><script>alert(1)</script>"
        server = self._extra_player(**tour)
        with serving(server):
            status, _, body = request(server.server_address[1], "GET", "/")
            text = body.decode("utf-8")
            self.assertEqual(status, 200)
            self.assertNotIn("</script><script>alert(1)", text)
            self.assertIn("\\u003c/script\\u003e\\u003cscript\\u003ealert(1)", text)

    def test_start_path_is_used_for_proxy_root(self):
        server = self._extra_player(start=f"http://127.0.0.1:{self.upstream_port}/next")
        with serving(server):
            status, _, body = request(server.server_address[1], "GET", "/")
            text = body.decode("utf-8")
            self.assertEqual(status, 200)
            self.assertIn("id='done'", text)
            self.assertIn("__SWARM_TOUR__", text)

    def test_unreachable_upstream_returns_502(self):
        # Hold the port bound (but not listening) so it is refused and cannot be
        # handed to the player server itself while the test runs.
        probe = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        probe.bind(("127.0.0.1", 0))
        unused_port = probe.getsockname()[1]
        self.addCleanup(probe.close)
        server = self._extra_player(start=f"http://127.0.0.1:{unused_port}/")
        with serving(server):
            status, _, body = request(server.server_address[1], "GET", "/")
            self.assertEqual(status, 502)
            self.assertIn("could not reach", body.decode("utf-8"))

    def test_start_pointing_back_at_player_returns_502(self):
        server = self._extra_player()
        with serving(server):
            port = server.server_address[1]
            server.tour = dict(server.tour)
            server.tour["start"] = f"http://127.0.0.1:{port}/"
            server.target_host = "127.0.0.1"
            server.target_port = port
            status, _, body = request(port, "GET", "/")
            self.assertEqual(status, 502)
            self.assertIn("points back at the player", body.decode("utf-8"))


if __name__ == "__main__":
    unittest.main()
