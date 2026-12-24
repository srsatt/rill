import { render } from "solid-js/web";
import { Bilingual } from "../components/Bilingual";

customElements.define("rill-passage", class extends HTMLElement {
  private dispose?: () => void;

  connectedCallback() {
    const card = JSON.parse(this.dataset.passage!);
    this.replaceChildren();
    this.dispose = render(() => <Bilingual card={card} />, this);
  }

  disconnectedCallback() {
    this.dispose?.();
  }
});

export async function highlightCard(root: ParentNode) {
  const blocks = root.querySelectorAll<HTMLElement>(".content-card pre code[class^=language-]");
  if (!blocks.length) return;
  const highlighter = await import("../shared/highlight").catch(() => undefined);
  if (!highlighter) return;
  for (const block of blocks) {
    const html = highlighter.highlight(block.textContent ?? "", block.className.slice(9));
    if (html) {
      block.classList.add("hljs");
      block.innerHTML = html;
    }
  }
}
