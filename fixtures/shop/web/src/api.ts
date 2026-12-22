export type Order = { id: number; customer: string; quantity: number; total_cents: number; created_at: string };

async function parse<T>(response: Response): Promise<T> {
  if (!response.ok) throw new Error(`Request failed with status ${response.status}`);
  return response.json() as Promise<T>;
}

// Replaced fetch("/api/legacy-orders"), which no longer exists.
export async function fetchOrders(): Promise<Order[]> {
  return parse(await fetch("/api/orders"));
}

export async function createOrder(customerId: number, quantity: number): Promise<{ id: number }> {
  return parse(
    await fetch("/api/orders", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ customer_id: customerId, quantity }),
    }),
  );
}

export async function fetchResource(resource: string): Promise<unknown> {
  return parse(await fetch(`/api/${resource}`));
}
