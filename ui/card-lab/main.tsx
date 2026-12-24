import { createMemo, createSignal, For, Show } from "solid-js";
import { render } from "solid-js/web";
import { examples } from "./examples";
import { modelPrompt, parseCard, schemaText, type Sample } from "./catalog";
import { Presentation } from "./Card";
import "./style.css";

const format = (sample: Sample) => JSON.stringify({ version: 1, card: sample.card }, null, 2);
const tabs = ["Model JSON", "Raw input", "Schema"] as const;
const paths = [
  "M4 5h6l2 2h8v12H4Z", "M12 2l9 5v10l-9 5-9-5V7ZM3 7l9 5 9-5M12 12v10",
  "M4 8l8-5 8 5v9l-8 4-8-4ZM4 8l8 5 8-5M12 13v8M8 5.5l8 5V14",
  "M4 5h16M4 10h16M4 15h12M4 20h8", "M8 6l-6 6 6 6M16 6l6 6-6 6M14 4l-4 16",
  "M3 5h12M9 2v3M5 8l7 7M13 5Q12 13 3 17M12 21l5-12 5 12M14 17h6",
  "M3 4h18v16H3ZM3 17l6-6 4 4 3-3 5 5M15 8h.1"
];

function Lab() {
  const [selected, select] = createSignal(0);
  const [tab, changeTab] = createSignal<typeof tabs[number]>(tabs[0]);
  const [drafts, setDrafts] = createSignal(examples.map(format));
  const [wide, setWide] = createSignal(false);
  const [full, setFull] = createSignal(true);
  let stage!: HTMLDivElement;
  const [notice, setNotice] = createSignal("");
  const sample = () => examples[selected()];
  const json = () => drafts()[selected()];
  const result = createMemo(() => parseCard(json(), sample()));
  const update = (value: string) => setDrafts(prev => prev.map((item, i) => i === selected() ? value : item));
  const raw = () => [sample().request, sample().raw, sample().asset && "Attachment " + sample().asset?.id + " · " + sample().asset?.description].filter(Boolean).join("\n\n");
  const content = () => tab() === "Schema" ? schemaText : tab() === "Raw input" ? raw() : json();
  let timer: number;
  async function copy(value: string, label: string) {
    try {
      await navigator.clipboard.writeText(value);
      setNotice(label + " copied");
    } catch { setNotice("Clipboard unavailable. Select the text to copy."); }
    clearTimeout(timer);
    timer = window.setTimeout(() => setNotice(""), 2600);
  }
  return <>
    <header>
      <h1><b>Rill</b><span>/</span> Card lab</h1>
      <button class="primary" onClick={() => copy(modelPrompt(sample()), "Prompt, schema and input")}>Copy model prompt</button>
    </header>
    <main>
      <nav aria-label="Examples">
        <For each={examples}>{(example, i) => <>
          {i() === 0 && <h2>Entity</h2>}{i() === 3 && <h2>Reading</h2>}
          <button aria-pressed={i() === selected()} onClick={() => { select(i()); stage.scrollTop = 0; }}>
            <svg width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" viewBox="0 0 24 24" aria-hidden="true"><path d={paths[i()]} /></svg>{example.name}
          </button>
        </>}</For>
      </nav>
      <section class="canvas" aria-label="Card preview">
        <div class="bar">
          <div class="switch" role="group" aria-label="Card content">
            <button aria-pressed={!full()} onClick={() => { setFull(false); stage.scrollTop = 0; }}>Preview</button>
            <button aria-pressed={full()} onClick={() => { setFull(true); stage.scrollTop = 0; }}>Full card</button>
          </div>
          <div class="switch size" role="group" aria-label="Card width"><button aria-pressed={!wide()} onClick={() => setWide(false)}>Phone</button>
          <button aria-pressed={wide()} onClick={() => setWide(true)}>Wide</button></div>
        </div>
        <div ref={stage} class="stage">
          <article classList={{ wide: wide() }}>
            <div class="origin"><span>{sample().stream}</span><span>{sample().source}</span></div>
            <Show when={result().card} keyed fallback={<p class="plain">{sample().raw}</p>}>
              {card => <Presentation card={card} sample={sample()} full={full()} />}
            </Show>
          </article>
        </div>
      </section>
      <section class="inspector" aria-label="Card data">
        <div class="bar">
          <div class="tabs"><For each={tabs}>{name =>
            <button aria-pressed={tab() === name} onClick={() => changeTab(name)}>{name}</button>
          }</For></div>
          <button class="copy" aria-label="Copy current tab" title="Copy current tab" onClick={() => copy(content(), tab())}>
            <svg width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" aria-hidden="true"><rect x="8" y="8" width="13" height="13" rx="2"/><path d="M16 5V3H3v13h2"/></svg>
          </button>
        </div>
        <textarea value={content()} aria-label={tab()} spellcheck={false} autocapitalize="off" autocomplete="off" readOnly={tab() !== tabs[0]} onInput={e => update(e.currentTarget.value)} />
        <footer>
          <div role="status" classList={{ error: !!result().error }}>{result().error ? result().error + " Showing raw text." : "Valid · Card schema v1"}</div>
          <button disabled={json() === format(sample())} onClick={() => update(format(sample()))}>Reset</button>
        </footer>
        <p class="note">Sample output · Edit Model JSON to update both views. No model is connected.</p>
      </section>
    </main>
    <div role="status" class="notice">{notice()}</div>
  </>;
}

render(Lab, document.getElementById("lab")!);
