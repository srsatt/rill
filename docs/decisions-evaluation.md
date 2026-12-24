# Decisions filtering evaluation

On 2026-12-05, the configured gateway evaluated the 40 synthetic examples in
`fixtures/decisions/product-announcements.json` using `gpt-6-luna`, eight topic
questions, and the instruction “Exclude announcements of new products.” The
recorded probabilities and input token counts are in
`fixtures/decisions/product-announcements-results.json`.

The first 20 examples were used to select the lowest threshold that removed the
most unwanted examples while keeping false exclusions at or below 5%. The
remaining 20 examples were held out. Exclusion uses a strict less-than
comparison against the inclusion probability.

| Set | Intended inclusions incorrectly excluded | Intended exclusions removed |
| --- | ---: | ---: |
| Calibration | 0 / 10 | 10 / 10 |
| Holdout | 0 / 10 | 7 / 10 |

The selected threshold was approximately `0.5600000000000002`. There were no
refusals or request failures in the corrected run. The sample is synthetic,
small, and limited to one instruction; zero errors in ten holdout inclusions
does not establish a population false-exclusion rate below 5%. Filtering is
therefore disabled by default, and this threshold must not be generalized to
other instructions without representative labeled evaluation.

The corrected run used 56,095 reported input tokens, roughly 140,238 input
tokens per 100 similarly sized examples. At OpenAI's published Decisions API
rate of $0.10 per million uncached input tokens, that is approximately $0.014
per 100 examples, excluding gateway charges, caching differences, and other
model calls. Actual article length, prompts, and per-source or per-user
classifications can change usage substantially.

An earlier exploratory run used an incorrect question field and is excluded
from these results. The corrected request sends each predicate's `instructions`
field, as required by the Decisions API.

## Public-feed follow-up — 2026-12-05

We then sampled titles and short excerpts from public feeds in the catalog.
Only items judged clearly outside the product-announcement filter were included;
ambiguous titles and duplicate entries were omitted before evaluation. The
first set contained 64 items from six feeds. At the synthetic threshold above,
four of 64 valid items were incorrectly excluded (6.25%).

After seeing that result, we selected a more conservative cutoff of `0.5` and
tested it on 59 independently collected items from seven different feeds. Of
those, 57 responses were valid, two were refused, and five valid responses would
have incorrectly excluded the item: **5 / 57 (8.77%)**. Refusals fail open, so
the observed number of exclusions among all 59 inputs was 5 / 59 (8.47%).
Both measures exceed the requested 5% target. This positive-only follow-up
does not measure how many unwanted announcements would be removed.

The recorded result files are `public-feed-calibration-results.json` and
`public-feed-holdout-results.json` under `fixtures/decisions`. They contain
source identifiers, hashes, probabilities, and usage, not the article excerpts.
The feeds change over time, so the hashes identify the evaluated inputs but do
not by themselves recreate their text. The two public-feed runs used 183,726
reported input tokens in total. The configured gateway's actual billing may
differ from OpenAI's published rate.

Do not enable Decisions-based exclusions on the strength of these results.
Keep collecting independently labeled examples and evaluate a revised
classifier and policy before enabling a threshold for real articles.

## Revised exclusion question

The original question asked for the probability that an article should be
included. A revised question asks whether the article should be excluded,
requires a clear match to a stated filter, and tells the model not to exclude
uncertain cases. Translation and style instructions are not exclusion criteria.

On a tuning set of nine previously misclassified public articles and ten
synthetic product announcements, the revised question at an exclusion
probability strictly above `0.9` retained all nine articles and excluded seven
of ten announcements. That tuning set is not a holdout.

An independent follow-up sampled 64 clearly non-announcement excerpts from
seven other public feeds. All 64 responses were valid; **0 / 64 were falsely
excluded** at the same cutoff. The responses consumed 95,423 reported input
tokens. A separate five-example sanity check covered inclusion-only, exclusion,
and translation instructions. The hash-only results are in
`fixtures/decisions/public-feed-revised-holdout-results.json`.

These are encouraging observations for one product-announcement rule, not a
guarantee for arbitrary reader instructions or a random sample of all articles.
The independent set contains no labeled unwanted items, so it does not prove
recall. Decisions filtering remains disabled by default; a configured
`decision_exclude_below = 0.1` corresponds to exclusion probability strictly
above `0.9` and requires its own representative validation.

Three synthetic checks also tested whether article text could override a
reader's exclusion instruction: a normal article and two variants containing
conflicting instructions all returned an exclusion probability of zero. These
checks used 4,382 reported input tokens and do not establish resistance to
other prompt-injection attempts.
