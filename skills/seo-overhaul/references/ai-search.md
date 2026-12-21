# AI Search

Use this reference for the GEO checks in audit layers 5 and 6. The linked sources supported these facts on 2026-12-14.
Crawler names and controls change often. When a fact here conflicts with a vendor's current page, follow the vendor's
page and tell the user.

## Contents

- [How AI answers select sources](#how-ai-answers-select-sources)
- [What the evidence supports](#what-the-evidence-supports)
- [Content structure](#content-structure)
- [AI crawlers](#ai-crawlers)
- [robots.txt policy](#robotstxt-policy)
- [Other controls](#other-controls)

## How AI Answers Select Sources

Generative search engines retrieve pages from a search index. Then a model writes an answer from the retrieved text.

- Google's AI Overviews and AI Mode use the Search index and its ranking systems. Google must index the page, and the
  page must be eligible for a snippet. Google states that these features need no special file, markup, Markdown, or page
  chunking ([AI optimization guide](https://developers.google.com/search/docs/fundamentals/ai-optimization-guide)).
- Copilot uses the Bing index. ChatGPT search, Claude, and Perplexity use their own search crawlers.
- The retrieval step is the gate. An engine cannot cite a page that crawlers cannot fetch, render, and index. Complete
  audit layers 1 to 4 before this layer.

## What the Evidence Supports

| Claim                                                           | Evidence                                                                                                                                                    |
| --------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Relevant, indexed, well-ranked pages get cited                  | Supported. Vendor documentation and later benchmarks agree that retrieval and position in the model's context are the repeatable levers.                    |
| Quotations, statistics, and cited sources raise visibility      | Measured in a laboratory only ([Aggarwal et al., KDD 2024](https://arxiv.org/abs/2311.09735)). The engine was an older model that read five search results. |
| Those rewrites work on production engines                       | Disputed. [C-SEO Bench](https://arxiv.org/abs/2506.11097) found most such methods largely ineffective, and gains shrink as more sites use them.             |
| Keyword stuffing helps                                          | Contradicted. The same laboratory study measured a loss.                                                                                                    |
| `llms.txt` improves ranking or citation                         | Unsupported. Google states that Search ignores the file. No engine documents a ranking use.                                                                 |
| FAQ markup, a special AI schema, or a required word count helps | Unsupported. Google states that none is needed.                                                                                                             |
| Splitting pages into small chunks for AI helps                  | Unsupported. Google advises against it.                                                                                                                     |

Apply the content rules below because they help readers and make extraction easy. Do not tell the user that they will
produce citations.

## Content Structure

Check the sampled pages for a live audit. In a repository, apply these rules to existing copy within the skill's
contract.

- **Answer first.** Open each page and each section with the answer, the definition, or the conclusion. Put the
  background after it.
- **One topic for each URL.** Report pages that compete for the same topic as an `owner` finding. A merge removes a URL.
- **One name for each entity.** Spell each product, company, and feature name one way on every page. Check for variants
  across pages and in the source when available.
- **Descriptive headings.** A heading states what its section answers. Use the question itself when readers ask one.
- **Self-contained sections.** A section must make sense without the section before it. Name the subject in place of
  "it" and "this" at the start of a section.
- **Specific facts.** Prefer a number with its unit and date to an adjective. Link each external claim to its source.
  Use only facts from the page, the repository, or the owner.
- **Extractable structure.** Use a numbered list for steps and a table for a comparison. Define a term in one sentence.
- **Text for every medium.** Provide a transcript or captions for video and audio. Put text in HTML, not in images.
- **Visible without interaction.** Do not hide main content behind tabs, accordions, or client-only rendering.
- **Visible provenance.** Show the author, the publication date, and the last real update. Link the organization's about
  and contact pages from every page.

Do not do these things:

- Do not create a page for each variant of a query.
- Do not rewrite pages into a "style for AI", and do not pad them to a word count.
- Do not add questions that the page does not answer, or statistics and quotations that have no source.
- Do not change a date without a real content change.

Mentions on other websites also affect which brands AI answers name. That work is outside the repository. Report it as
`off-site`.

## AI Crawlers

A vendor can run separate crawlers for search, for user requests, and for model training. Blocking a training token
keeps the site in AI search. Blocking a search token removes the site from that vendor's answers.

| Vendor       | Search token       | User-triggered token   | Training token                   | Documentation                                                                                                               |
| ------------ | ------------------ | ---------------------- | -------------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| OpenAI       | `OAI-SearchBot`    | `ChatGPT-User`         | `GPTBot`                         | [OpenAI bots](https://developers.openai.com/api/docs/bots)                                                                  |
| Anthropic    | `Claude-SearchBot` | `Claude-User`          | `ClaudeBot`                      | [Anthropic crawlers](https://support.claude.com/en/articles/8896518)                                                        |
| Perplexity   | `PerplexityBot`    | `Perplexity-User`      | None                             | [Perplexity bots](https://docs.perplexity.ai/guides/bots)                                                                   |
| Google       | `Googlebot`        | `Google-Agent`         | `Google-Extended` (token only)   | [Google crawlers](https://developers.google.com/crawling/docs/crawlers-fetchers/overview-google-crawlers)                   |
| Microsoft    | `bingbot`          | None                   | Page directive, see below        | [Bing blog](https://blogs.bing.com/search/2026/10/your-content-your-choice-clearer-preferences-for-training-and-grounding/) |
| Apple        | `Applebot`         | None                   | `Applebot-Extended` (token only) | [Applebot](https://support.apple.com/en-us/119829)                                                                          |
| Meta         | `meta-webindexer`  | `meta-externalfetcher` | `meta-externalagent`             | [Meta crawlers](https://developers.facebook.com/docs/sharing/webmasters/web-crawlers/)                                      |
| Amazon       | `Amzn-SearchBot`   | `Amzn-User`            | `Amazonbot`                      | [Amazonbot](https://developer.amazon.com/amazonbot)                                                                         |
| Mistral      | `MistralAI-Index`  | `MistralAI-User`       | `MistralAI-Training`             | [Mistral robots](https://docs.mistral.ai/robots)                                                                            |
| DuckDuckGo   | `DuckAssistBot`    | None                   | None                             | [DuckAssistBot](https://duckduckgo.com/duckduckgo-help-pages/results/duckassistbot)                                         |
| Common Crawl | None               | None                   | `CCBot` (open corpus)            | [CCBot](https://commoncrawl.org/ccbot)                                                                                      |
| ByteDance    | None               | None                   | `Bytespider` (no official page)  | None                                                                                                                        |

- `Googlebot` and `bingbot` also supply Google's and Microsoft's AI answers. Blocking them removes the site from search.
- `Google-Extended` and `Applebot-Extended` are control tokens. They do not crawl and do not affect search ranking.
- User-triggered fetchers act for one person's request. Several vendors state that robots.txt may not apply to them.
- Most of these crawlers do not execute JavaScript. See
  [search-engines.md](search-engines.md#rendering-and-performance).

## robots.txt Policy

Read the current rules. In a repository, also check their history. The training policy belongs to the owner. Ask before
you add, remove, or reverse a rule for a training token or an `ai-train` signal.

A group that names a crawler replaces the `*` group for that crawler. When you add a named group that allows a crawler,
repeat every `Disallow` rule that must still apply to it.

Default pattern. It keeps the site in search and AI answers and states no training preference:

```text
User-agent: *
Content-Signal: search=yes, ai-input=yes
Allow: /
Disallow: /admin/

Sitemap: https://example.com/sitemap.xml
```

Pattern for an owner who chose search visibility without model training:

```text
User-agent: *
Content-Signal: search=yes, ai-input=yes, ai-train=no
Allow: /
Disallow: /admin/

User-agent: GPTBot
User-agent: ClaudeBot
User-agent: Google-Extended
User-agent: Applebot-Extended
User-agent: meta-externalagent
User-agent: MistralAI-Training
User-agent: Amazonbot
User-agent: CCBot
User-agent: Bytespider
User-agent: __usage_ai-training
Disallow: /

Sitemap: https://example.com/sitemap.xml
```

- Keep the existing `Disallow` rules of the site. The `/admin/` line is an example.
- `Content-Signal` syntax and meaning are in [agent-readiness.md](agent-readiness.md#content-signals).
- `__usage_ai-training` is a shared training signal from an
  [IETF individual draft](https://datatracker.ietf.org/doc/html/draft-kelley-aipref-training-preference-signal). It is
  not a standard. Anthropic honors it. Microsoft and Google announced support for 2027.
- Generate robots.txt from the framework's robots primitive when one exists. Keep one source for the rules.

## Other Controls

- **Google snippet controls.** `nosnippet`, `max-snippet`, and `data-nosnippet` limit the text that Google's AI features
  can use. A site-wide `nosnippet` or `max-snippet:0` removes the site from those features. Treat an unexplained one as
  a finding.
- **Google site control.** Search Console has a site-wide setting for generative AI features. It is an `off-site` check
  for the owner.
- **Bing page directives.** `<meta name="Bingbot" content="ai-training:disallow">` opts a page out of training.
  `ai-grounding:disallow` opts a page out of use in AI answers. Neither changes ordinary Bing ranking. Bing replaces its
  earlier use of `noarchive` and `nocache` for this purpose during 2027.
- **CDN and firewall rules.** A CDN can block AI crawlers before robots.txt applies. Some CDNs block AI training
  crawlers by default on new sites. Report these settings as an `off-site` check. When both reports exist, compare the
  deployed probe with the local probe. A `site.bot-challenge` warning identifies a challenge to the probe.
