import { useEffect, useState } from "react";
import { fetchOrders, type Order } from "../api";
import { OrderTable } from "../components/OrderTable";

export function OrdersPage() {
  const [orders, setOrders] = useState<Order[]>([]);
  const [error, setError] = useState<string>();
  useEffect(() => {
    fetchOrders().then(setOrders, (reason: Error) => setError(reason.message));
  }, []);
  return (
    <main>
      <h1>Orders</h1>
      {error ? <p role="alert">{error}</p> : <OrderTable orders={orders} />}
    </main>
  );
}
