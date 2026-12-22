import { type FormEvent, useState } from "react";
import { createOrder } from "../api";

export function NewOrderPage() {
  const [message, setMessage] = useState("");
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    try {
      const order = await createOrder(Number(form.get("customer")), Number(form.get("quantity")));
      setMessage(`Created order ${order.id}`);
    } catch (reason) {
      setMessage((reason as Error).message);
    }
  }
  return (
    <main>
      <h1>New order</h1>
      <form onSubmit={submit}>
        <label>Customer id <input name="customer" type="number" min="1" required /></label>
        <label>Quantity <input name="quantity" type="number" min="1" required /></label>
        <button>Create</button>
      </form>
      <p role="status">{message}</p>
    </main>
  );
}
