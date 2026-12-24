import { createEffect, createSignal, createUniqueId, For, onCleanup, onMount, Show } from "solid-js";
import type { Card, Sentence, Word } from "../shared/card-types";

type Selection = { trigger: HTMLButtonElement; item: Word | Sentence };

function parts(sentence: Sentence) {
  const tokens: (string | Word)[] = [];
  let rest = sentence.original;
  for (const word of sentence.words) {
    const i = rest.indexOf(word.text);
    tokens.push(rest.slice(0, i), word);
    rest = rest.slice(i + word.text.length);
  }
  return [...tokens, rest];
}

export function Bilingual(props: { card: Extract<Card, { kind: "bilingual" }> }) {
  const { sourceLanguage, targetLanguage, sentences } = props.card;
  const [selected, select] = createSignal<Selection>();
  const id = createUniqueId();
  let text!: HTMLParagraphElement;
  let margin!: HTMLDivElement;
  let popup!: HTMLDivElement;

  onMount(() => {
    // Track the last line of each sentence without inserting breaks in the text.
    const markers = Array.from(margin.querySelectorAll("button"));
    const observer = new ResizeObserver(() => {
      const ends = Array.from(text.querySelectorAll<HTMLElement>(".sentence .word:last-of-type"), word => word.offsetTop);
      const height = markers[0].offsetHeight;
      let bottom = 0;
      for (const [i, marker] of markers.entries()) {
        const gap = Math.max(0, ends[i] - bottom);
        marker.style.marginTop = gap + "px";
        bottom += gap + height;
      }
    });
    observer.observe(text);
    onCleanup(() => observer.disconnect());
  });

  function toggle(trigger: HTMLButtonElement, item: Word | Sentence) {
    select(selected()?.trigger === trigger ? undefined : { trigger, item });
  }

  createEffect(() => {
    const current = selected();
    if (!current) return;
    const rect = current.trigger.getBoundingClientRect();
    const left = rect.left + (rect.width - popup.offsetWidth) / 2;
    const source = "original" in current.item
      ? text.querySelector(".highlighted")?.getBoundingClientRect() ?? rect : rect;
    const above = source.top - popup.offsetHeight - 8;
    const below = source.bottom + 8;
    const maxTop = innerHeight - popup.offsetHeight - 12;
    const preferBelow = "original" in current.item || rect.bottom >= text.getBoundingClientRect().bottom - 2;
    const top = below <= maxTop && (preferBelow || above < 12) ? below : above;
    popup.style.left = Math.max(12, Math.min(left, innerWidth - popup.offsetWidth - 12)) + "px";
    popup.style.top = Math.max(12, Math.min(top, maxTop)) + "px";

    const dismiss = (event: Event) => {
      const target = event.target;
      if (!(target instanceof Node) || (!popup.contains(target) && !current.trigger.contains(target))) select();
    };
    const escape = (event: KeyboardEvent) => { if (event.key === "Escape") select(); };
    document.addEventListener("pointerdown", dismiss);
    document.addEventListener("focusin", dismiss);
    document.addEventListener("keydown", escape);
    document.addEventListener("scroll", dismiss, true);
    window.addEventListener("resize", dismiss);
    onCleanup(() => {
      document.removeEventListener("pointerdown", dismiss);
      document.removeEventListener("focusin", dismiss);
      document.removeEventListener("keydown", escape);
      document.removeEventListener("scroll", dismiss, true);
      window.removeEventListener("resize", dismiss);
    });
  });

  return <div class="bilingual">
    <p ref={text} lang={sourceLanguage}>
      <For each={sentences}>{(sentence, index) => <>
        {index() > 0 && " "}
        <span class="sentence" classList={{ highlighted: selected()?.item === sentence }}>
          <For each={parts(sentence)}>{part => typeof part === "string" ? part :
            <button class="word" aria-expanded={selected()?.item === part} aria-controls={id}
              onClick={event => toggle(event.currentTarget, part)}>{part.text}</button>}
          </For>
        </span>
      </>}</For>
    </p>
    <div ref={margin} class="translation-margin">
      <For each={sentences}>{(sentence, index) =>
        <button title="Translate sentence" aria-label={`Translate sentence ${index() + 1}`} aria-controls={id}
          aria-expanded={selected()?.item === sentence} onClick={event => toggle(event.currentTarget, sentence)}>
          <svg width="19" height="19" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d="M3 5h12M9 2v3M5 8l7 7M13 5Q12 13 3 17M12 21l5-12 5 12M14 17h6"/>
          </svg>
        </button>
      }</For>
    </div>
    <div ref={popup} id={id} role="status" class="translation-popup" hidden={!selected()}>
      <Show when={selected()?.item} keyed>{item => <>
        {"text" in item && <strong lang={sourceLanguage}>{item.lemma || item.text}</strong>}
        <span lang={targetLanguage}>{item.translation}</span>
      </>}</Show>
    </div>
  </div>;
}
