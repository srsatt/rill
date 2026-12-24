# Article extraction comparison

This comparison used ten saved public HTML pages on macOS, with a single
release-mode run per page. It compared Rill's extractor, Firecrawl's
`html-extractor` at commit `0a2b7432a20e356c2254f17e1b0acb2e79d88917`, and
`spider_transformations` 2.39.13 with readability and main-content options.
The comparison used the same placeholder base URL for each extractor; it does
not establish correctness of relative links or production performance.

| Page | Rill | Firecrawl | Spider |
| --- | ---: | ---: | ---: |
| [Julia Evans](https://jvns.ca/blog/2024/02/16/popular-git-config-options/) | 14,402 chars | 15,369 chars | 15,930 chars |
| [Rust 1.79](https://blog.rust-lang.org/2024/06/13/Rust-1.79.0/) | 5,397 | 8,577 | 5,753 |
| [antirez](https://antirez.com/news/144) | empty | 15,892 | 131 |
| [Wikipedia](https://en.wikipedia.org/wiki/Rust_(programming_language)) | 81,961 | 148,163 | 78,824 |
| [Go blog](https://go.dev/blog/loopvar-preview) | 7,159 | 7,886 | 8,070 |
| [Zig release notes](https://ziglang.org/download/0.13.0/release-notes.html) | 25,391 | 30,194 | 51 |
| [MDN](https://developer.mozilla.org/en-US/docs/Web/HTML/Element/article) | 3,878 | 5,435 | 109 |
| [Paul Graham](https://paulgraham.com/greatwork.html) | empty | 66,954 | 67,801 |
| [Hacker News discussion](https://news.ycombinator.com/item?id=40000000) | 5,987 | 1,014 | 195 |
| [Example Domain](https://example.com/) | 156 | 156 | 171 |

Character counts measure output size, not quality. Spot inspection found that
Firecrawl recovered content from two pages Rill rejected and removed some Rust
page navigation, while Spider's readability output was nearly empty on several
pages. Firecrawl's current Rust `output_text` option returns no plain-text
result, and its Markdown contains formatting artifacts on some pages. Its
quality score was not calibrated against this corpus.

A separate release-mode microbenchmark processed the same ten pages ten times
per executable on macOS. Rill's measurement below includes the new fallback.
RSS and executable sizes include each small benchmark program and its linked
dependencies, so they are not the deployed Rill binary's incremental cost.

| Extractor | Time for 100 extractions | Peak RSS | Benchmark executable |
| --- | ---: | ---: | ---: |
| Rill with fallback | 436 ms | 31,653,888 bytes | 5,144,416 bytes |
| Firecrawl | 224 ms | 22,396,928 bytes | 3,280,640 bytes |
| Spider | 464 ms | 24,330,240 bytes | 5,128,864 bytes |

These are single process runs, not a statistically controlled benchmark; the
extractors do different work and their output quality differs.

Rill therefore uses Firecrawl only when its existing extractor finds fewer
than 80 characters. The fallback keeps Markdown in the text field; the reader
currently displays it as text. It does not replace Telegram handling, network
policy, challenge rejection, or the sanitizer. More multilingual, newsletter,
paywalled, and JavaScript-only pages and repeated memory and timing measurements
are needed before using the candidate as the primary extractor.

A separate live catalog check of the Julia Evans feed exposed a collection
detection problem: ten ordinary feed entries produced ten expanded parents and
128 derived links. A prose-dominance check reduced that particular poll to one
expanded parent and 19 derived links; nine stories were created before the
temporary browser test ended, and the feed displayed stories. The rule is a
heuristic, and long mixed newsletters can still be misclassified. Explicit
per-item collection overrides remain available. Embedding jobs now have a
higher queue priority so story creation is not held behind a long expansion
backlog.

Spider's `default-features = false` configuration failed to compile in this
comparison; enabling its default features compiled successfully. The public
crates.io package named `html-extractor` belongs to a different project, so the
Firecrawl dependency is pinned by Git revision.
