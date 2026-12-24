import profile from "./profile.svg";

const projectNotes = "## Getting started\n\nInstall the native binary for your platform, then check the local setup.\n\n```\nnpm install --global guest-sandbox\nguest-sandbox doctor\n```\n\n## Supported platforms\n\n- macOS on Apple Silicon\n- Linux on x64 or arm64\n- Windows on x64\n\nThe first run downloads the Linux kernel and the other runtime files. Docker Desktop and sudo are not required.";
const modelNotes = "## Input and output\n\nFeed the model a 16 kHz mono recording. It returns a German transcript with timestamps at the start of each segment.\n\n## Where it struggles\n\nOverlapping speech and loud background music can obscure words. Review names and technical terms against the recording before quoting an interview.";
const packageNotes = "## Convert a feed date\n\n```javascript\nimport { parseDate } from \"@birch/feed-time\";\n\nconst date = parseDate(\n  \"Tue, 03 Jun 2025 09:00:00 +0200\"\n);\n```\n\nThe result is `2025-06-03T07:00:00Z`. An unrecognized input returns `null`, so the caller can decide how to handle missing dates.";
const train = "The night train is back on Friday. Bikes travel free for the first month.\n\nBook a bike space when you reserve a seat. There are only eight on each train.\n\nAt the station, follow the bicycle symbols to the rear carriage. Staff will open the wide doors ten minutes before departure.\n\nIf the bike spaces are full, try the Saturday morning service. It runs the same route and carries twice as many bikes.";
const trail = "The northern loop is open again. All the climbing comes before the lake.\n\nThe path reaches its highest point at 460 metres, about five kilometres from the start. The next stretch drops through the forest to the water.\n\nAt the lake, follow the blue signs to finish the 12 km loop. Take the short trail back if the weather turns.";

export const examples = [
  {
    name: "Project", source: "GitHub", stream: "Technology",
    raw: "vercel-labs/guest-sandbox\nGitHub snapshot · Language: Rust · Stars: 1 · Forks: 0 · License: MIT\nRun real Linux microVMs on your own machine behind a Vercel Sandbox-compatible HTTP API. No Docker Desktop, no sudo. Native binaries for macOS (Apple Silicon), Linux (x64 and arm64), Windows (x64).\n\n" + projectNotes,
    card: {
      kind: "entity", category: "Project", name: "vercel-labs/guest-sandbox",
      description: "Run Linux microVMs on your own machine through a Vercel Sandbox-compatible HTTP API.",
      markdown: projectNotes,
      facts: [{ label: "Language", value: "Rust" }, { label: "Stars", value: "1" }, { label: "Forks", value: "0" }, { label: "License", value: "MIT" }]
    }
  },
  {
    name: "Model", source: "Hugging Face", stream: "AI",
    raw: "Sample model card · Boreal / Finch Small. Transcribes German interviews locally on a CPU. 84 million parameters. License Apache-2.0. Does not distinguish speakers.\n\n" + modelNotes,
    card: {
      kind: "entity", category: "Speech model", name: "Finch Small",
      description: "Transcribes German interviews on a CPU. It doesn’t distinguish between speakers.",
      markdown: modelNotes,
      facts: [{ label: "Language", value: "German" }, { label: "Parameters", value: "84 million" }, { label: "License", value: "Apache-2.0" }]
    }
  },
  {
    name: "Package", source: "npm", stream: "Technology",
    raw: "Sample package · @birch/feed-time 2.4.0. Turns inconsistent RSS publication dates into UTC timestamps. Node.js 20+. No runtime dependencies. MIT license.\n\n" + packageNotes,
    card: {
      kind: "entity", category: "Package", name: "@birch/feed-time",
      description: "Converts inconsistent RSS dates into UTC timestamps without runtime dependencies.",
      markdown: packageNotes,
      facts: [{ label: "Version", value: "2.4.0" }, { label: "Runtime", value: "Node.js 20+" }, { label: "License", value: "MIT" }]
    }
  },
  {
    name: "Simple text", source: "City notes", stream: "Local",
    raw: train,
    card: { kind: "text", text: train }
  },
  {
    name: "Markdown", source: "Engineering notes", stream: "Technology",
    raw: "Deduplicating a feed. Several sources can point to the same URL. Keep the first mention of each canonical URL in the ranked list, preserving order. TypeScript example: const seen = new Set<string>(); const feed = stories.filter(({ url }) => { if (seen.has(url)) return false; seen.add(url); return true; }); Avoid merging different URLs purely because their headlines match.",
    card: {
      kind: "markdown", title: "Deduplicating a feed", summary: "Several sources can point to the same story. Keep its first appearance in the ranked list.",
      markdown: "## Preserve the order\n\nUse a **set of canonical URLs** and keep each URL once.\n\n```typescript\nconst seen = new Set<string>();\nconst feed = stories.filter(({ url }) => {\n  if (seen.has(url)) return false;\n  seen.add(url);\n  return true;\n});\n```\n\nA matching headline alone isn’t enough to merge two stories."
    }
  },
  {
    name: "Bilingual", source: "Stadtjournal", stream: "German",
    request: "Translate German into English, sentence by sentence, and include word meanings.",
    raw: "Unterwegs in Berlin\nDie neue Brücke ist offen. Jetzt fahren mehr Menschen mit dem Fahrrad. Früher mussten sie einen langen Umweg nehmen. Heute dauert der Weg zum Bahnhof nur zehn Minuten. Am Abend leuchten kleine Lampen am Geländer.",
    card: {
      kind: "bilingual", title: "Unterwegs in Berlin", sourceLanguage: "de", targetLanguage: "en",
      sentences: [
        { original: "Die neue Brücke ist offen.", translation: "The new bridge is open.", words: [
          { text: "Die", translation: "the" }, { text: "neue", translation: "new", lemma: "neu" },
          { text: "Brücke", translation: "bridge", lemma: "die Brücke" }, { text: "ist", translation: "is", lemma: "sein" }, { text: "offen", translation: "open" }
        ] },
        { original: "Jetzt fahren mehr Menschen mit dem Fahrrad.", translation: "More people are cycling now.", words: [
          { text: "Jetzt", translation: "now" }, { text: "fahren", translation: "ride" }, { text: "mehr", translation: "more" },
          { text: "Menschen", translation: "people", lemma: "der Mensch" }, { text: "mit", translation: "by" }, { text: "dem", translation: "the" },
          { text: "Fahrrad", translation: "bicycle", lemma: "das Fahrrad" }
        ] },
        { original: "Früher mussten sie einen langen Umweg nehmen.", translation: "They used to have to take a long detour.", words: [
          { text: "Früher", translation: "in the past" },
          { text: "mussten", translation: "had to", lemma: "müssen" },
          { text: "sie", translation: "they" },
          { text: "einen", translation: "a", lemma: "ein" },
          { text: "langen", translation: "long", lemma: "lang" },
          { text: "Umweg", translation: "detour", lemma: "der Umweg" },
          { text: "nehmen", translation: "take" }
        ] },
        { original: "Heute dauert der Weg zum Bahnhof nur zehn Minuten.", translation: "Now the trip to the station takes just ten minutes.", words: [
          { text: "Heute", translation: "now" },
          { text: "dauert", translation: "takes", lemma: "dauern" },
          { text: "der", translation: "the" },
          { text: "Weg", translation: "journey", lemma: "der Weg" },
          { text: "zum", translation: "to the", lemma: "zu dem" },
          { text: "Bahnhof", translation: "station", lemma: "der Bahnhof" },
          { text: "nur", translation: "only" },
          { text: "zehn", translation: "ten" },
          { text: "Minuten", translation: "minutes", lemma: "die Minute" }
        ] },
        { original: "Am Abend leuchten kleine Lampen am Geländer.", translation: "In the evening, small lights glow along the railing.", words: [
          { text: "Am", translation: "in the", lemma: "an dem" },
          { text: "Abend", translation: "evening", lemma: "der Abend" },
          { text: "leuchten", translation: "glow" },
          { text: "kleine", translation: "small", lemma: "klein" },
          { text: "Lampen", translation: "lights", lemma: "die Lampe" },
          { text: "am", translation: "along the", lemma: "an dem" },
          { text: "Geländer", translation: "railing", lemma: "das Geländer" }
        ] }
      ]
    }
  },
  {
    name: "Image post", source: "Trail log", stream: "Outdoors",
    raw: trail,
    asset: { id: "route_1", description: "Elevation profile of a 12 km route. It climbs to 460 m near the 5 km mark and then descends towards the lake.", src: profile },
    card: { kind: "image", assetId: "route_1", alt: "The 12 km loop climbs to 460 m around kilometre five, then descends towards the lake.", text: trail }
  }
];
