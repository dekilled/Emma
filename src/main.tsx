import { createRoot } from "react-dom/client";
import App from "./App";
import "@fontsource-variable/figtree";
import "@fontsource-variable/literata";
import "@fontsource-variable/literata/wght-italic.css";
import "./style.css";

createRoot(document.getElementById("root")!).render(<App />);
