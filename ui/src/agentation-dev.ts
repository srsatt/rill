import { createElement, type FunctionComponent } from "react";
import { createRoot } from "react-dom/client";
import { Agentation, type AgentationProps } from "agentation";

export function mountAgentation(): void {
  const container = document.createElement("div");
  document.body.append(container);
  createRoot(container).render(createElement(Agentation as FunctionComponent<AgentationProps>, { endpoint: "http://127.0.0.1:4747" }));
}
