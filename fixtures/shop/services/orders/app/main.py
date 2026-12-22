from fastapi import FastAPI
from pydantic import BaseModel, PositiveInt

from app import pricing_client, repository

app = FastAPI()


class NewOrder(BaseModel):
    customer_id: PositiveInt
    quantity: PositiveInt


@app.get("/api/orders")
def get_orders() -> list[dict]:
    return repository.list_orders()


@app.post("/api/orders", status_code=201)
def create_order(order: NewOrder) -> dict:
    total_cents = pricing_client.quote(order.quantity)
    order_id = repository.insert_order(order.customer_id, order.quantity, total_cents)
    return {"id": order_id, "total_cents": total_cents}
