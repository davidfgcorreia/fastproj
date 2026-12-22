import type { Order } from "../api";

export function OrderTable({ orders }: { orders: Order[] }) {
  return (
    <table>
      <thead><tr><th>Customer</th><th>Quantity</th><th>Total</th><th>Date</th></tr></thead>
      <tbody>
        {orders.map((order) => (
          <tr key={order.id}>
            <td>{order.customer}</td><td>{order.quantity}</td>
            <td>${(order.total_cents / 100).toFixed(2)}</td><td>{order.created_at}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
