# seo-overhaul

- **Relationship:** independent synthesis with external inspiration. It is not a fork of any skill, and no upstream
  prose or code was copied.
- **Origin:** the creation request on 2026-12-14 asked for inspiration from popular SEO and AEO skills on
  [skills.sh](https://skills.sh/) and for a high score on [isitagentready.com](https://isitagentready.com/). A read-only
  survey ranked skills by install count through `https://skills.sh/api/search` and read the sources below.
- **Facts:** the reference files rest on primary sources, not on the surveyed skills: Google Search Central, Bing and
  IndexNow documentation, vendor crawler pages, the cited papers, the live isitagentready.com scanner and its published
  fix guides, and the linked specifications. Each reference file links its sources and carries the 2026-12-14
  verification date.
- **Last reconciled base:** none. No mechanical merge base exists.

## Sources Considered

Each marker is the latest commit that changed the path when it was reviewed on 2026-12-14. A marker records a
guidance-only review, not a merge base.

| Source                                                                                          | Path                                  | Marker                                     | License    |
| ----------------------------------------------------------------------------------------------- | ------------------------------------- | ------------------------------------------ | ---------- |
| [coreyhaines31/marketingskills](https://github.com/coreyhaines31/marketingskills)               | `skills/seo-audit`, `skills/ai-seo`   | `d9fcfab83f6fe2dc3e365f8bb1466b010316518f` | MIT        |
| [coreyhaines31/marketingskills](https://github.com/coreyhaines31/marketingskills)               | `skills/schema`                       | `a6df23b661ec49af4a164b14404564b3ea68fae4` | MIT        |
| [squirrelscan/skills](https://github.com/squirrelscan/skills)                                   | `skills/audit-website`                | `621d6458bfe83d08d3ddedd08f6d0bdf7eb8b351` | MIT        |
| [squirrelscan/skills](https://github.com/squirrelscan/skills)                                   | `skills/agent-experience-audit`       | `b0a6a596009deae77e8b99666af348093dde2c51` | MIT        |
| [addyosmani/web-quality-skills](https://github.com/addyosmani/web-quality-skills)               | `skills/seo`                          | `c6b06ad1285cd6b129b58455b2eec96ab6b67fa7` | MIT        |
| [evilmartians/agent-skills](https://github.com/evilmartians/agent-skills)                       | `skills/llms-visibility`              | `14cc6a4a924fe7724614062647edc3dba9573dc5` | MIT        |
| [hostinger/mcp](https://github.com/hostinger/mcp)                                               | `skills/make-website-agent-ready`     | `b1f1205cd3cc03f5698a24c35b78912b7bac70f2` | MIT        |
| [jpcaparas/skills](https://github.com/jpcaparas/skills)                                         | `skills/research/isitagentready`      | `3ece51c80641771420f515f15ddc5cab120238b9` | None found |
| [mrkevops/skills](https://github.com/mrkevops/skills)                                           | `aeo/cloudflare-agent-readiness`      | `eabefdde0f0dd35353c99e1b8f330dbd327df141` | MIT        |
| [daniel-locatelli/skills](https://github.com/daniel-locatelli/skills)                           | `skills/web/auditing-agent-readiness` | `6fcc39d78739f3109aabb58592a9c7a029b82ed4` | MIT        |
| [AgriciDaniel/claude-seo](https://github.com/AgriciDaniel/claude-seo)                           | `skills/seo-audit`                    | `6d0acdadeb79df27cb4d6980bb85fa19f6e05dbf` | MIT        |
| [firecrawl/firecrawl-workflows](https://github.com/firecrawl/firecrawl-workflows)               | `skills/firecrawl-seo-audit`          | `0654339b06ba379566c719d1dcc379b457a0a301` | ISC        |
| [isitagentready.com fix guides](https://isitagentready.com/.well-known/agent-skills/index.json) | `/.well-known/agent-skills/*`         | Revision unknown. Fetched 2026-12-14.      | Not stated |

The `jpcaparas/skills` repository reports no license. Only the idea listed below was taken from it.

## Concept Mapping

These mappings record ideas, not files eligible for content merges.

| Idea                                                                                    | Source                                        | Destination                                                     |
| --------------------------------------------------------------------------------------- | --------------------------------------------- | --------------------------------------------------------------- |
| Audit order that starts with crawling and indexing                                      | `marketingskills` `seo-audit`                 | `SKILL.md` audit layers                                         |
| Evidence ranking, and the rule that a named robots group replaces the wildcard group    | `marketingskills` `ai-seo`                    | `references/search-engines.md`, `references/ai-search.md`       |
| Check Google's feature support before adding a structured data type                     | `marketingskills` `schema`                    | `references/structured-data.md`                                 |
| Look for intent before calling a restriction a defect. An unchecked rule is not a pass. | `squirrelscan` `audit-website`                | `SKILL.md` contract                                             |
| Never change crawler rules without the owner. Make no citation promise.                 | `squirrelscan` `agent-experience-audit`       | `SKILL.md` contract and approval list                           |
| No invented ranking weights. `llms.txt` is optional.                                    | `web-quality-skills` `seo`                    | `references/search-engines.md`, `references/agent-readiness.md` |
| Markdown negotiation with quality values, `Vary: Accept`, and per-page Markdown routes  | `evilmartians` `llms-visibility`              | `references/implementation.md`                                  |
| Classify each finding as a code fix, an owner decision, or off-site work                | `hostinger` `make-website-agent-ready`        | `SKILL.md` finding classes                                      |
| Keep source results and deployed results separate                                       | `jpcaparas` `isitagentready`                  | `SKILL.md` baseline step                                        |
| Never publish a discovery file for a capability that does not exist                     | `mrkevops` `cloudflare-agent-readiness`       | `SKILL.md` contract, `references/agent-readiness.md`            |
| Record a check that does not apply as declined, with its reason                         | `daniel-locatelli` `auditing-agent-readiness` | `SKILL.md` finding classes                                      |
| Never invent prices, credentials, or ratings                                            | `claude-seo` `seo-audit`                      | `SKILL.md` contract                                             |
| No invented overall score and no traffic forecast                                       | `firecrawl-seo-audit`                         | `SKILL.md` contract                                             |
| Scanner check names, pass criteria, and levels                                          | isitagentready.com scanner and fix guides     | `references/agent-readiness.md`, `scripts/probe-site.ts`        |

## Local Behavior and Safe Update Boundary

Preserve these local decisions:

- The skill implements fixes in the source repository and verifies them against a production build. Most surveyed skills
  audit a live URL and stop at recommendations.
- `scripts/probe-site.ts` is local work with no upstream. It has no dependency on a hosted scanner, a paid API, or a
  vendor CLI.
- The skill refuses composite scores, citation promises, fabricated facts, and discovery files for services that do not
  exist.
- The AI training policy stays an owner decision.
- For AI Catalog, the probe checks the required structure in the
  [specification](https://github.com/Agent-Card/ai-catalog/blob/main/specification/ai-catalog.md). It requires
  `specVersion`, permits empty `entries`, and checks the required entry fields. The
  [scanner fix guide](https://isitagentready.com/.well-known/agent-skills/ard/SKILL.md) expects non-empty entries and
  recommends a version. Report a valid empty catalog with a separate scanner warning. These AI Catalog facts were
  verified on 2026-12-21.
- For `agent.link-headers`, recognize the
  [AI Catalog relation](https://github.com/Agent-Card/ai-catalog/blob/main/specification/ai-catalog.md#link-relation-discovery)
  and the [scanner's `ard` alias](https://isitagentready.com/.well-known/agent-skills/link-headers/SKILL.md). Check
  catalog structure separately. The 2026-12-31 review also verified the scanner's support for `Content-Usage` and MCP
  cards in AI catalogs. The local probe checks only `Content-Signal` and the fixed MCP card path for these two checks.
  Keep those limits explicit when interpreting results.

Review future source changes for useful guidance only. Do not merge content from any source or infer a baseline from the
markers. When a review changes a fact, verify it against the primary source first, and update the verification date in
the affected reference file.
