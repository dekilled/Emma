import { createRoot } from "react-dom/client";
import App from "./App";
import "@fontsource-variable/figtree";
import "@fontsource-variable/literata";
import "@fontsource-variable/nunito";
import "@fontsource-variable/literata/wght-italic.css";
import { applyLook, loadLook } from "./look";
import "./style.css";

applyLook(loadLook());
createRoot(document.getElementById("root")!).render(<App />);
