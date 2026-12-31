import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { IN_TENDWRIGHT } from "@patchhivehq/ui/tendwright";

import { Front } from "./front";
import "./home.css";

// These opened the control center when it was the front page.
const oldLink = ["run", "filter"].some((name) => new URLSearchParams(window.location.search).has(name));

// Without Tendwright's session there is nothing to put in front of the control center.
if (!IN_TENDWRIGHT || oldLink) {
  window.location.replace(`/control/${window.location.search}`);
} else {
  createRoot(document.getElementById("root")!).render(
    <StrictMode>
      <Front />
    </StrictMode>,
  );
}
