import os
import sqlite3
from pathlib import Path

DB_DIR = Path(__file__).resolve().parents[3] / "db"


def connect() -> sqlite3.Connection:
    path = Path(os.environ.get("SHOP_DB", DB_DIR / "shop.db"))
    is_new = not path.exists()
    connection = sqlite3.connect(path)
    connection.row_factory = sqlite3.Row
    if is_new:
        connection.executescript((DB_DIR / "schema.sql").read_text())
        connection.executescript((DB_DIR / "seed.sql").read_text())
    return connection


def list_orders() -> list[dict]:
    with connect() as connection:
        rows = connection.execute(
            """
            SELECT orders.id, customers.name AS customer, quantity, total_cents, created_at
            FROM orders JOIN customers ON customers.id = orders.customer_id
            ORDER BY orders.id
            """
        )
        return [dict(row) for row in rows]


def insert_order(customer_id: int, quantity: int, total_cents: int) -> int:
    with connect() as connection:
        cursor = connection.execute(
            "INSERT INTO orders (customer_id, quantity, total_cents, created_at)"
            " VALUES (?, ?, ?, date('now'))",
            (customer_id, quantity, total_cents),
        )
        return cursor.lastrowid
