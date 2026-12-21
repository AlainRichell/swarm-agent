"""Tests for the demo shop: storage, auth, product management and HTTP smoke."""

from __future__ import annotations

import http.client
import tempfile
import threading
import unittest
from pathlib import Path
from urllib.parse import urlencode

from demo import db as store
from demo.app import create_server, parse_price_to_cents


def header_value(headers, name: str):
    for key, value in headers:
        if key.lower() == name.lower():
            return value
    return None


class DemoDbTests(unittest.TestCase):
    def test_init_seeds_products_and_admin(self):
        with tempfile.TemporaryDirectory() as directory:
            database = Path(directory) / "shop.db"
            store.init_db(database)
            products = store.list_products(database)
            self.assertEqual(len(products), 6)
            admin = store.get_admin(database, store.DEMO_USERNAME)
            self.assertIsNotNone(admin)
            self.assertTrue(store.verify_password(store.DEMO_PASSWORD, admin["password_hash"]))
            self.assertFalse(store.verify_password("wrong", admin["password_hash"]))
            self.assertFalse(store.verify_password("x", "not-a-hash"))

    def test_add_delete_and_reset(self):
        with tempfile.TemporaryDirectory() as directory:
            database = Path(directory) / "shop.db"
            store.init_db(database)
            product_id = store.add_product(database, "Test item", "For tests.", "Tools", 100, 2)
            self.assertEqual(len(store.list_products(database)), 7)
            self.assertTrue(store.delete_product(database, product_id))
            self.assertFalse(store.delete_product(database, product_id))
            self.assertEqual(len(store.list_products(database)), 6)

            store.add_product(database, "Another item", "For tests.", "Tools", 100, 2)
            store.init_db(database, reset=True)
            products = store.list_products(database)
            self.assertEqual(len(products), 6)
            self.assertEqual(products[0]["name"], "Cedar desk organizer")


class DemoShopHttpTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.db_path = Path(self.tmp.name) / "shop.db"
        self.server = create_server(port=0, db_path=self.db_path, quiet=True)
        self.port = self.server.server_address[1]
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        self.thread.start()
        self.addCleanup(self._cleanup)

    def _cleanup(self):
        self.server.shutdown()
        self.server.server_close()
        self.thread.join(timeout=5)
        self.tmp.cleanup()

    def request(self, method: str, path: str, body=None, headers=None):
        connection = http.client.HTTPConnection("127.0.0.1", self.port, timeout=10)
        try:
            payload = body.encode("utf-8") if isinstance(body, str) else body
            connection.request(method, path, body=payload, headers=headers or {})
            response = connection.getresponse()
            data = response.read()
            return response.status, response.getheaders(), data
        finally:
            connection.close()

    def form_request(self, path: str, fields: dict, cookie: str | None = None):
        headers = {"Content-Type": "application/x-www-form-urlencoded"}
        if cookie:
            headers["Cookie"] = cookie
        return self.request("POST", path, body=urlencode(fields), headers=headers)

    def login(self) -> str:
        status, headers, _ = self.form_request(
            "/admin/login", {"username": store.DEMO_USERNAME, "password": store.DEMO_PASSWORD}
        )
        self.assertEqual(status, 303)
        self.assertEqual(header_value(headers, "Location"), "/admin")
        set_cookie = header_value(headers, "Set-Cookie")
        self.assertIn("swarm_sid=", set_cookie)
        self.assertIn("HttpOnly", set_cookie)
        self.assertIn("SameSite=Lax", set_cookie)
        return set_cookie.split(";", 1)[0]

    def test_catalog_page(self):
        status, headers, body = self.request("GET", "/")
        text = body.decode("utf-8")
        self.assertEqual(status, 200)
        self.assertIn("text/html", header_value(headers, "Content-Type"))
        self.assertEqual(text.count('class="product-card"'), 6)
        self.assertIn("Cedar desk organizer", text)
        self.assertIn("Pocket multimeter", text)
        self.assertIn("6 in catalog", text)
        self.assertIn('href="/admin"', text)
        self.assertIn('href="/static/style.css"', text)

    def test_anonymous_admin_redirects_to_login(self):
        status, headers, _ = self.request("GET", "/admin")
        self.assertEqual(status, 303)
        self.assertEqual(header_value(headers, "Location"), "/admin/login")

    def test_login_page(self):
        status, _, body = self.request("GET", "/admin/login")
        text = body.decode("utf-8")
        self.assertEqual(status, 200)
        for marker in ('id="username"', 'id="password"', 'id="login-submit"', 'action="/admin/login"'):
            self.assertIn(marker, text)

    def test_login_failure(self):
        status, headers, body = self.form_request(
            "/admin/login", {"username": "admin", "password": "wrong"}
        )
        text = body.decode("utf-8")
        self.assertEqual(status, 401)
        self.assertIn("Invalid username or password.", text)
        self.assertIn('value="admin"', text)
        self.assertIsNone(header_value(headers, "Set-Cookie"))

    def test_login_success_admin_page_and_logout(self):
        cookie = self.login()
        status, _, body = self.request("GET", "/admin", headers={"Cookie": cookie})
        text = body.decode("utf-8")
        self.assertEqual(status, 200)
        for marker in (
            'id="admin-session"',
            'id="admin-panel"',
            "Signed in as admin",
            "Add a product",
            "Current stock",
            "Cedar desk organizer",
            "6 product(s) in the catalog.",
        ):
            self.assertIn(marker, text)

        status, headers, _ = self.request("GET", "/admin/login", headers={"Cookie": cookie})
        self.assertEqual(status, 303)
        self.assertEqual(header_value(headers, "Location"), "/admin")

        status, headers, _ = self.request("POST", "/admin/logout", headers={"Cookie": cookie})
        self.assertEqual(status, 303)
        self.assertEqual(header_value(headers, "Location"), "/admin/login")
        self.assertIn("Max-Age=0", header_value(headers, "Set-Cookie"))

        status, headers, _ = self.request("GET", "/admin", headers={"Cookie": cookie})
        self.assertEqual(status, 303)
        self.assertEqual(header_value(headers, "Location"), "/admin/login")

    def test_unauthenticated_add_is_rejected(self):
        status, headers, _ = self.form_request(
            "/admin/products/add",
            {"name": "No auth", "description": "x", "category": "Tools", "price": "1", "stock": "1"},
        )
        self.assertEqual(status, 303)
        self.assertEqual(header_value(headers, "Location"), "/admin/login")
        self.assertEqual(len(store.list_products(self.db_path)), 6)

    def test_add_product_validation_errors(self):
        cookie = self.login()
        status, _, body = self.form_request(
            "/admin/products/add",
            {"name": "", "description": "", "category": "", "price": "abc", "stock": "-1"},
            cookie=cookie,
        )
        text = body.decode("utf-8")
        self.assertEqual(status, 400)
        self.assertIn("Name must be 1-80 characters.", text)
        self.assertIn("Category must be 1-40 characters.", text)
        self.assertIn("Description must be 1-200 characters.", text)
        self.assertIn("Price must be a number", text)
        self.assertIn("Stock must be a whole number", text)
        self.assertEqual(len(store.list_products(self.db_path)), 6)

    def test_add_and_delete_product(self):
        cookie = self.login()
        status, headers, _ = self.form_request(
            "/admin/products/add",
            {
                "name": "Brass ruler",
                "description": "Etched 30 cm ruler.",
                "category": "Desk",
                "price": "12.50",
                "stock": "4",
            },
            cookie=cookie,
        )
        self.assertEqual(status, 303)
        self.assertEqual(header_value(headers, "Location"), "/admin")

        status, _, body = self.request("GET", "/admin", headers={"Cookie": cookie})
        admin_text = body.decode("utf-8")
        self.assertEqual(status, 200)
        self.assertIn("Brass ruler", admin_text)
        self.assertIn("Etched 30 cm ruler.", admin_text)
        self.assertIn("$12.50", admin_text)
        self.assertIn("7 product(s) in the catalog.", admin_text)

        status, _, body = self.request("GET", "/")
        self.assertIn("Brass ruler", body.decode("utf-8"))
        self.assertIn("7 in catalog", body.decode("utf-8"))

        product = next(item for item in store.list_products(self.db_path) if item["name"] == "Brass ruler")
        status, headers, _ = self.request(
            "POST", f"/admin/products/{product['id']}/delete", headers={"Cookie": cookie}
        )
        self.assertEqual(status, 303)
        self.assertEqual(header_value(headers, "Location"), "/admin")

        status, _, body = self.request("GET", "/admin", headers={"Cookie": cookie})
        self.assertEqual(status, 200)
        self.assertNotIn("Brass ruler", body.decode("utf-8"))
        self.assertEqual(len(store.list_products(self.db_path)), 6)

    def test_add_product_with_comma_price(self):
        cookie = self.login()
        status, _, _ = self.form_request(
            "/admin/products/add",
            {"name": "Shop stool", "description": "Solid ash.", "category": "Workshop", "price": "79,90", "stock": "2"},
            cookie=cookie,
        )
        self.assertEqual(status, 303)
        product = next(item for item in store.list_products(self.db_path) if item["name"] == "Shop stool")
        self.assertEqual(product["price_cents"], 7990)

    def test_static_assets_and_404(self):
        status, headers, body = self.request("GET", "/static/style.css")
        self.assertEqual(status, 200)
        self.assertEqual(header_value(headers, "Content-Type"), "text/css; charset=utf-8")
        self.assertIn(b"--paper", body)

        status, _, body = self.request("GET", "/nope")
        self.assertEqual(status, 404)
        self.assertIn("Nothing on this shelf.", body.decode("utf-8"))

        status, _, body = self.request("GET", "/favicon.ico")
        self.assertEqual(status, 204)
        self.assertEqual(body, b"")

    def test_price_parser(self):
        self.assertEqual(parse_price_to_cents("24.90"), 2490)
        self.assertEqual(parse_price_to_cents("24,9"), 2490)
        self.assertEqual(parse_price_to_cents(" 7 "), 700)
        self.assertEqual(parse_price_to_cents("0"), 0)
        self.assertEqual(parse_price_to_cents("12.345"), 1235)
        self.assertEqual(parse_price_to_cents("100000"), 10_000_000)
        for raw in ("", "abc", "NaN", "Infinity", "-1", "100000.01"):
            with self.subTest(raw=raw):
                with self.assertRaises(ValueError):
                    parse_price_to_cents(raw)


if __name__ == "__main__":
    unittest.main()
