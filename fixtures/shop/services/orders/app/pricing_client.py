import os

import httpx

PRICING_URL = os.environ.get("PRICING_URL", "http://127.0.0.1:8102")


def quote(quantity: int) -> int:
    response = httpx.post(f"{PRICING_URL}/quote", json={"quantity": quantity})
    response.raise_for_status()
    return response.json()["total_cents"]
