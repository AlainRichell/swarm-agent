"""HTTP server for the SWARM demo shop (stdlib + SQLite)."""

from __future__ import annotations

import argparse
import secrets
import sys
from decimal import ROUND_HALF_UP, Decimal, InvalidOperation
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, unquote, urlsplit

if __package__ in (None, ""):
    sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
    from demo import db as store
    from demo import views
else:
    from . import db as store
    from . import views

STATIC_DIR = Path(__file__).resolve().parent / "static"
COOKIE_NAME = "swarm_sid"


def parse_price_to_cents(raw: str) -> int:
    text = (raw or "").strip().replace(",", ".")
    if not text:
        raise ValueError("Price is required.")
    try:
        amount = Decimal(text)
    except InvalidOperation as exc:
        raise ValueError("Price must be a number, for example 24.90.") from exc
    if not amount.is_finite():
        raise ValueError("Price must be a finite number.")
    if amount < 0 or amount > 100000:
        raise ValueError("Price must be between 0 and 100000.")
    return int((amount * 100).quantize(Decimal("1"), rounding=ROUND_HALF_UP))


class DemoServer(ThreadingHTTPServer):
    daemon_threads = True
    allow_reuse_address = True

    def __init__(self, server_address, db_path: str | Path, quiet: bool = True):
        self.db_path = Path(db_path)
        self.sessions: dict[str, str] = {}
        self.quiet = quiet
        super().__init__(server_address, DemoHandler)

    def handle_error(self, request, client_address) -> None:
        exc = sys.exc_info()[1]
        if isinstance(exc, (ConnectionResetError, ConnectionAbortedError, BrokenPipeError)):
            return
        super().handle_error(request, client_address)


class DemoHandler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    server_version = "SWARMDemoShop/0.1"

    def log_message(self, format: str, *args) -> None:  # noqa: A002
        if not getattr(self.server, "quiet", True):
            super().log_message(format, *args)

    # ----- response helpers -------------------------------------------------

    def _send(self, status: int, body: bytes | str, content_type: str, headers=None) -> None:
        payload = body.encode("utf-8") if isinstance(body, str) else body
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(payload)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        for key, value in headers or []:
            self.send_header(key, value)
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(payload)

    def _html(self, html: str, status: int = 200) -> None:
        self._send(status, html, "text/html; charset=utf-8")

    def _redirect(self, location: str, status: int = 303, cookie: str | None = None) -> None:
        self.send_response(status)
        self.send_header("Location", location)
        self.send_header("Content-Length", "0")
        self.send_header("Cache-Control", "no-store")
        if cookie:
            self.send_header("Set-Cookie", cookie)
        self.end_headers()

    # ----- request helpers --------------------------------------------------

    def _session_id(self) -> str | None:
        cookie_header = self.headers.get("Cookie") or ""
        for chunk in cookie_header.split(";"):
            name, separator, value = chunk.strip().partition("=")
            if separator and name == COOKIE_NAME:
                return unquote(value)
        return None

    def _current_admin(self) -> str | None:
        session_id = self._session_id()
        if not session_id:
            return None
        return self.server.sessions.get(session_id)  # type: ignore[attr-defined]

    def _require_admin(self) -> str | None:
        admin = self._current_admin()
        if not admin:
            self._redirect("/admin/login")
            return None
        return admin

    def _read_form(self) -> dict[str, str]:
        raw = getattr(self, "_raw_body", b"")
        if not raw:
            return {}
        text = raw.decode("utf-8", "replace")
        parsed = parse_qs(text, keep_blank_values=True, max_num_fields=50)
        return {key: values[0] for key, values in parsed.items() if values}

    # ----- routes -----------------------------------------------------------

    def do_GET(self) -> None:  # noqa: N802
        path = urlsplit(self.path).path
        if path == "/":
            self._get_products()
        elif path == "/static/style.css":
            self._get_css()
        elif path == "/favicon.ico":
            self.send_response(204)
            self.send_header("Content-Length", "0")
            self.end_headers()
        elif path in ("/admin", "/admin/"):
            self._get_admin()
        elif path in ("/admin/login", "/admin/login/"):
            self._get_login()
        else:
            self._html(views.not_found_page(), 404)

    def do_POST(self) -> None:  # noqa: N802
        # Drain the body before routing: unauthenticated handlers redirect without
        # reading the form, and leftover bytes would poison the next keep-alive request.
        try:
            length = int(self.headers.get("Content-Length") or 0)
        except ValueError:
            length = 0
        self._raw_body = self.rfile.read(length) if length > 0 else b""
        path = urlsplit(self.path).path
        if path == "/admin/login":
            self._post_login()
        elif path == "/admin/logout":
            self._post_logout()
        elif path == "/admin/products/add":
            self._post_add()
        elif path.startswith("/admin/products/") and path.endswith("/delete"):
            self._post_delete(path)
        else:
            self._html(views.not_found_page(), 404)

    def _get_products(self) -> None:
        products = store.list_products(self.server.db_path)  # type: ignore[attr-defined]
        self._html(views.products_page(products))

    def _get_css(self) -> None:
        stylesheet = STATIC_DIR / "style.css"
        if not stylesheet.is_file():
            self._html(views.not_found_page(), 404)
            return
        self._send(200, stylesheet.read_bytes(), "text/css; charset=utf-8")

    def _get_login(self) -> None:
        if self._current_admin():
            self._redirect("/admin")
            return
        self._html(views.login_page())

    def _get_admin(self) -> None:
        admin = self._current_admin()
        if not admin:
            self._redirect("/admin/login")
            return
        products = store.list_products(self.server.db_path)  # type: ignore[attr-defined]
        self._html(views.admin_page(admin, products))

    def _post_login(self) -> None:
        form = self._read_form()
        username = (form.get("username") or "").strip()
        password = form.get("password") or ""
        admin_row = store.get_admin(self.server.db_path, username) if username else None  # type: ignore[attr-defined]
        if admin_row is None or not store.verify_password(password, admin_row["password_hash"]):
            self._html(views.login_page("Invalid username or password.", username), 401)
            return
        previous = self._session_id()
        if previous:
            self.server.sessions.pop(previous, None)  # type: ignore[attr-defined]
        session_id = secrets.token_urlsafe(24)
        self.server.sessions[session_id] = admin_row["username"]  # type: ignore[attr-defined]
        cookie = f"{COOKIE_NAME}={session_id}; Path=/; HttpOnly; SameSite=Lax"
        self._redirect("/admin", cookie=cookie)

    def _post_logout(self) -> None:
        session_id = self._session_id()
        if session_id:
            self.server.sessions.pop(session_id, None)  # type: ignore[attr-defined]
        cookie = f"{COOKIE_NAME}=; Path=/; Max-Age=0; HttpOnly; SameSite=Lax"
        self._redirect("/admin/login", cookie=cookie)

    def _post_add(self) -> None:
        admin = self._require_admin()
        if admin is None:
            return
        form = self._read_form()
        cleaned = {
            key: (form.get(key) or "").strip()
            for key in ("name", "description", "category", "price", "stock")
        }
        errors: list[str] = []
        if not cleaned["name"] or len(cleaned["name"]) > 80:
            errors.append("Name must be 1-80 characters.")
        if not cleaned["category"] or len(cleaned["category"]) > 40:
            errors.append("Category must be 1-40 characters.")
        if not cleaned["description"] or len(cleaned["description"]) > 200:
            errors.append("Description must be 1-200 characters.")
        price_cents: int | None = None
        try:
            price_cents = parse_price_to_cents(cleaned["price"])
        except ValueError as exc:
            errors.append(str(exc))
        stock: int | None = None
        try:
            stock = int(cleaned["stock"])
            if stock < 0 or stock > 100_000:
                raise ValueError
        except ValueError:
            errors.append("Stock must be a whole number between 0 and 100000.")

        if errors or price_cents is None or stock is None:
            products = store.list_products(self.server.db_path)  # type: ignore[attr-defined]
            self._html(views.admin_page(admin, products, " ".join(errors), form=cleaned), 400)
            return

        store.add_product(  # type: ignore[attr-defined]
            self.server.db_path,
            cleaned["name"],
            cleaned["description"],
            cleaned["category"],
            price_cents,
            stock,
        )
        self._redirect("/admin")

    def _post_delete(self, path: str) -> None:
        admin = self._require_admin()
        if admin is None:
            return
        parts = [part for part in path.split("/") if part]
        # /admin/products/<id>/delete
        if len(parts) == 4 and parts[2].isdigit():
            store.delete_product(self.server.db_path, int(parts[2]))  # type: ignore[attr-defined]
        self._redirect("/admin")


def create_server(
    port: int = 8765,
    db_path: str | Path | None = None,
    host: str = "127.0.0.1",
    quiet: bool = True,
    reset_db: bool = False,
) -> DemoServer:
    database = Path(db_path) if db_path else store.DEFAULT_DB
    store.init_db(database, reset=reset_db)
    return DemoServer((host, port), database, quiet=quiet)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="SWARM demo shop (stdlib HTTP + SQLite)")
    parser.add_argument("--port", type=int, default=8765)
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--db", default=str(store.DEFAULT_DB))
    parser.add_argument("--reset-db", action="store_true", help="delete and re-seed the database")
    parser.add_argument("--verbose", action="store_true", help="log every request")
    args = parser.parse_args(argv)

    try:
        server = create_server(
            port=args.port,
            db_path=args.db,
            host=args.host,
            quiet=not args.verbose,
            reset_db=args.reset_db,
        )
    except OSError as exc:
        print(f"demo shop: could not bind {args.host}:{args.port}: {exc}", file=sys.stderr)
        return 1

    print(f"SWARM demo shop: http://{args.host}:{server.server_address[1]}/")
    print(f"Admin credentials: {store.DEMO_USERNAME} / {store.DEMO_PASSWORD}")
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        server.server_close()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
