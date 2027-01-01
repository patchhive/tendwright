import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App.jsx";
import { keepOldChoices } from "./locks.js";
import "./styles.css";
keepOldChoices(localStorage);
createRoot(document.getElementById("root")).render(<StrictMode><App /></StrictMode>);
