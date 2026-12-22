import { createRoot } from "react-dom/client";
import { NewOrderPage } from "./pages/NewOrderPage";
import { OrdersPage } from "./pages/OrdersPage";

const routes: Record<string, () => React.JSX.Element> = {
  "/": OrdersPage,
  "/new": NewOrderPage,
};
const Page = routes[window.location.pathname] ?? OrdersPage;

createRoot(document.getElementById("root")!).render(
  <>
    <nav><a href="/">Orders</a> <a href="/new">New order</a></nav>
    <Page />
  </>,
);
