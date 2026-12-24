import { For, Show } from "solid-js";
import MarkdownIt from "markdown-it";
import { highlight } from "../src/shared/highlight";
import "highlight.js/styles/github-dark.css";
import type { Card, Sample } from "./catalog";
import { Bilingual } from "../src/components/Bilingual";

const markdown = new MarkdownIt({
  html: false,
  highlight
}).disable(["image", "link", "autolink"]);

function excerpt(text: string) {
  const first = text.split("\n\n", 1)[0];
  return first.length > 200 ? first.slice(0, 200).trimEnd() + "…" : first;
}

export function Presentation(props: { card: Card; sample: Sample; full: boolean }) {
  const card = props.card;
  switch (card.kind) {
    case "entity": return <>
      <div class="entity"><span>{card.category}</span><h2>{card.name}</h2></div>
      <p>{card.description}</p>
      <Show when={card.facts?.length}><dl><For each={card.facts}>{fact =>
        <div><dt>{fact.label}</dt><dd>{fact.value}</dd></div>
      }</For></dl></Show>
      <Show when={props.full && card.markdown}>{body =>
        <div class="prose" innerHTML={markdown.render(body())} />
      }</Show>
    </>;
    case "text": return <>{card.title && <h2>{card.title}</h2>}<p class="plain">{props.full ? card.text : excerpt(card.text)}</p></>;
    case "markdown": return <>
      <h2>{card.title}</h2>
      {card.summary && <p>{card.summary}</p>}
      <Show when={props.full || !card.summary}>
        <div class="prose" innerHTML={markdown.render(card.markdown)} />
      </Show>
    </>;
    case "bilingual": return <>
      {card.title && <h2 lang={card.sourceLanguage}>{card.title}</h2>}
      <Show when={props.full ? card : { ...card, sentences: card.sentences.slice(0, 2) }} keyed>
        {passage => <Bilingual card={passage} />}
      </Show>
    </>;
    case "image": return <>
      <img classList={{ thumbnail: !props.full }} src={props.sample.asset?.src} alt={card.alt} />
      <p class="plain">{props.full ? card.text : excerpt(card.text)}</p>
    </>;
  }
}
