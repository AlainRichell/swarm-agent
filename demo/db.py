"""SQLite storage for the SWARM demo shop."""

from __future__ import annotations

import hashlib
import hmac
import secrets
import sqlite3
from pathlib import Path

DEFAULT_DB = Path(__file__).resolve().parent / "data" / "shop.db"
DEMO_USERNAME = "admin"
DEMO_PASSWORD = "swarm-demo"
PBKDF2_ITERATIONS = 120_000

SCHEMA = """
CREATE TABLE IF NOT EXISTS products (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    description TEXT NOT NULL,
    category TEXT NOT NULL,
    price_cents INTEGER NOT NULL CHECK (price_cents >= 0),
    stock INTEGER NOT NULL DEFAULT 0 CHECK (stock >= 0),
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS admins (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    username TEXT NOT NULL UNIQUE,
    password_hash TEXT NOT NULL
);
"""

SEED_PRODUCTS = (
    ("Cedar desk organizer", "Four compartments for pens, cables and notes.", "Desk", 2400, 18),
    ("Alder desk lamp", "Warm LED light with a brass dimmer dial.", "Lighting", 8900, 9),
    ("Field notebook", "A5 dot-grid notebook with a linen hard cover.", "Paper", 1800, 40),
    ("Canvas tool roll", "Waxed canvas roll with eight tool slots.", "Workshop", 4200, 14),
    ("Enamel mug", "Speckled 350 ml mug for coffee or tea.", "Kitchen", 1400, 26),
    ("Pocket multimeter", "Compact voltage and continuity tester.", "Tools", 6900, 7),
)


def hash_password(password: str, salt: bytes | None = None) -> str:
    salt = salt or secrets.token_bytes(16)
    digest = hashlib.pbkdf2_hmac(
        "sha256", password.encode("utf-8"), salt, PBKDF2_ITERATIONS
    )
    return f"{salt.hex()}${digest.hex()}"


def verify_password(password: str, stored: str) -> bool:
    try:
        salt_hex, digest_hex = stored.split("$", 1)
        salt = bytes.fromhex(salt_hex)
        expected = bytes.fromhex(digest_hex)
    except ValueError:
        return False
    actual = hashlib.pbkdf2_hmac(
        "sha256", password.encode("utf-8"), salt, PBKDF2_ITERATIONS
    )
    return hmac.compare_digest(actual, expected)


def connect(db_path: str | Path) -> sqlite3.Connection:
    connection = sqlite3.connect(str(db_path), timeout=10)
    connection.row_factory = sqlite3.Row
    connection.execute("PRAGMA foreign_keys = ON")
    return connection


def init_db(db_path: str | Path = DEFAULT_DB, reset: bool = False) -> Path:
    path = Path(db_path)
    path.parent.mkdir(parents=True, exist_ok=True)
    if reset and path.exists():
        path.unlink()
    connection = connect(path)
    try:
        connection.executescript(SCHEMA)
        admin_count = connection.execute("SELECT COUNT(*) FROM admins").fetchone()[0]
        if admin_count == 0:
            connection.execute(
                "INSERT INTO admins (username, password_hash) VALUES (?, ?)",
                (DEMO_USERNAME, hash_password(DEMO_PASSWORD)),
            )
        product_count = connection.execute("SELECT COUNT(*) FROM products").fetchone()[0]
        if product_count == 0:
            connection.executemany(
                "INSERT INTO products (name, description, category, price_cents, stock) "
                "VALUES (?, ?, ?, ?, ?)",
                SEED_PRODUCTS,
            )
        connection.commit()
    finally:
        connection.close()
    return path


def list_products(db_path: str | Path) -> list[sqlite3.Row]:
    connection = connect(db_path)
    try:
        return list(connection.execute("SELECT * FROM products ORDER BY id"))
    finally:
        connection.close()


def add_product(
    db_path: str | Path,
    name: str,
    description: str,
    category: str,
    price_cents: int,
    stock: int,
) -> int:
    connection = connect(db_path)
    try:
        cursor = connection.execute(
            "INSERT INTO products (name, description, category, price_cents, stock) "
            "VALUES (?, ?, ?, ?, ?)",
            (name, description, category, price_cents, stock),
        )
        connection.commit()
        return int(cursor.lastrowid)
    finally:
        connection.close()


def delete_product(db_path: str | Path, product_id: int) -> bool:
    connection = connect(db_path)
    try:
        cursor = connection.execute("DELETE FROM products WHERE id = ?", (product_id,))
        connection.commit()
        return cursor.rowcount > 0
    finally:
        connection.close()


def get_admin(db_path: str | Path, username: str) -> sqlite3.Row | None:
    connection = connect(db_path)
    try:
        return connection.execute(
            "SELECT * FROM admins WHERE username = ?", (username,)
        ).fetchone()
    finally:
        connection.close()
