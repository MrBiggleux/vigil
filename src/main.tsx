import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import { i18n } from "./i18n";
import "./styles.css";

// The language is known before the first render, so nothing flashes in English.
i18n.init().finally(() =>
  createRoot(document.getElementById("root")!).render(
    <StrictMode>
      <App />
    </StrictMode>,
  ),
);
