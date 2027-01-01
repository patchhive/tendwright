import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { rememberWorkspace } from "@patchhivehq/ui/sidebar-store";

import { App } from "./app";
import { Gate } from "./gate";
import "./control.css";

rememberWorkspace("hive-core");

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <Gate>{(leave) => <App onLeave={leave} />}</Gate>
  </StrictMode>,
);
