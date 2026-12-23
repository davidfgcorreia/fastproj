import "@xyflow/react/dist/style.css";
import "@fontsource-variable/mona-sans/wght.css";
import "@fontsource-variable/jetbrains-mono/wght.css";
import "./styles/tokens.css";
import "./styles/base.css";
import "./styles/controls.css";
import "./styles/shell.css";
import "./styles/panel.css";
import "./styles/map.css";
import "./styles/review.css";
import "./styles/design.css";
import "./styles/learn.css";
import { createRoot } from "react-dom/client";
import { App } from "./App";

createRoot(document.getElementById("root")!).render(<App />);
