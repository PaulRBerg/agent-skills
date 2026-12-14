---
argument-hint: "[production-url] [--audit-only]"
compatibility: Requires Git, local command and edit access, and Bun 1.4+ for the bundled site probe.
name: seo-overhaul
skill-dependencies:
  - chromium-browser
description:
  Use to audit and improve a website's visibility in search engines, AI answer engines, and AI agents from its source
  repository. Covers technical SEO, metadata, structured data, performance, AEO/GEO content structure, AI crawler rules,
  llms.txt, Markdown for agents, and the agent-readiness signals that scanners such as isitagentready.com score.
  Implements the fixes in the codebase and verifies them against a production build.
---

# SEO Overhaul

Audit a website from its source repository. Implement every safe improvement to its visibility in search engines, AI
answer engines, and AI agents. Then prove the result against a production build. User instructions take precedence over
this skill's defaults.

## Arguments

- `[production-url]`: the public origin of the deployed site. When it is absent, find the origin in the repository.
- `--audit-only`: run steps 1 to 3, report the findings, and edit nothing. A request for only an audit, a review, or a
  plan has the same effect.

## Contract

- Unless the run is audit-only, the request authorizes repository edits that resolve the findings. Implement them. A
  list of recommendations is not a completed run.
- Support every finding with a source location, a probe check ID, or command output. Record a check that did not run as
  `unverified`, never as a pass.
- A `noindex` directive, a robots.txt rule, or a blocked crawler can be deliberate. Before you change one, look for its
  reason in comments, history, and environment guards. Keep deliberate restrictions.
- Describe only content and capabilities that exist. Never invent reviews, ratings, prices, authors, credentials,
  statistics, or dates. Publish an API, MCP, or OAuth discovery file only for a service that exists. Search engines
  withdraw rich results for markup that the visible page does not support. Agents fail on endpoints that do not work.
- Do not add keyword stuffing, hidden text, doorway pages, or bulk filler pages. Serve crawlers and agents the same
  content that people see.
- You may rewrite titles, descriptions, headings, summaries, and alt text from facts that the page or repository already
  states. Do not add new product claims.
- Use the framework's own primitives for metadata, sitemaps, robots rules, and routes. Preserve the stack. Add a
  dependency only when no built-in primitive does the job.
- Keep existing URLs stable. When a fix must change a URL, add a permanent redirect and update every internal link.
- Do not promise rankings, traffic, or citations. Do not invent a composite score. Report a scanner score only as the
  scanner measured it.

Ask before each of these actions. Continue with all independent work while you wait.

- A deployment, a sitemap submission, an IndexNow ping, or a change in a search console, DNS, or CDN dashboard.
- A scan of a non-public URL by an external service.
- A change to the AI training policy: a rule that allows or disallows a training crawler, or an `ai-train` content
  signal.
- A change to URL structure, a page removal, or a new `noindex`.

## Workflow

### 1. Map the site

Read the repository instructions first. Then identify these facts from the source:

- The framework, its version, and how each route group renders: static, server-rendered, or client-only.
- The host and the files that set response headers, redirects, and edge logic.
- The production origin. Check the framework site setting, deploy configuration, `CNAME`, and README. If the request and
  the repository do not give it, ask. Canonical URLs, sitemaps, and structured data depend on it.
- The site type: content or marketing site, documentation, blog, store, web application, or API product. The type
  decides which checks apply.
- Every page template, its content source, and its locales.
- The existing search layer: metadata helpers, canonical logic, robots rules, sitemap, structured data, social images,
  redirects, and agent files.
- The build, preview, lint, type-check, and test commands.

### 2. Record the baseline

Build the site for production and serve that build locally. A development server emits different markup. Run the probe
against the local origin and save the report outside the repository:

```sh
bun run <skill-dir>/scripts/probe-site.ts http://localhost:<port> --sample 10 > <scratch>/baseline.json
```

Resolve `<skill-dir>` to the directory that contains this `SKILL.md`. Read [the probe section](#site-probe) before you
interpret the report.

- When the production URL is public, probe it too. Keep the two reports separate. The deployed report describes the last
  deployment, not the working tree.
- When the deployed report has a `site.bot-challenge` warning, a firewall answered the probe in place of the site.
  Follow [Bot challenges](#bot-challenges) before you interpret that report.
- A plain static server does not apply host header rules. When the host has a local emulator, use it. Otherwise record
  the header checks as `unverified` until a deployment exists.
- When the production URL is public, you may also record an external agent-readiness scan. Send only the public URL. See
  [agent-readiness.md](references/agent-readiness.md#scanners).
- When a Lighthouse tool is available, record its SEO results and its agentic browsing pass ratio.
- When the site cannot build or run locally, audit the source and the deployed site. Record every check that needs a
  local build as `unverified`.
- Stop every server that you start.

### 3. Audit

Audit the layers in this order. A defect in an earlier layer hides the value of later layers. Read each reference when
you reach its layer.

| Layer                        | Question                                                           | Reference                                           |
| ---------------------------- | ------------------------------------------------------------------ | --------------------------------------------------- |
| 1. Crawl and index           | Can crawlers fetch, render, and index each page under one URL?     | [search-engines.md](references/search-engines.md)   |
| 2. Rendering and performance | Is the content in the HTML, and does the page load fast?           | [search-engines.md](references/search-engines.md)   |
| 3. Metadata and previews     | Does each page describe itself to search results and link cards?   | [search-engines.md](references/search-engines.md)   |
| 4. Structured data           | Does markup state the page's entities truthfully?                  | [structured-data.md](references/structured-data.md) |
| 5. Content structure         | Can a reader or a model extract a direct answer from each section? | [ai-search.md](references/ai-search.md)             |
| 6. AI crawler access         | Do robots rules match the owner's search and training policy?      | [ai-search.md](references/ai-search.md)             |
| 7. Agent readiness           | Can an agent discover, read, and use the site without a browser?   | [agent-readiness.md](references/agent-readiness.md) |

Read [implementation.md](references/implementation.md) before you decide where a fix belongs in the detected framework
and host.

Give each finding a stable ID, its layer, its evidence, the affected templates, and the file that owns the fix. Use the
probe check ID when one exists. Assign exactly one class:

| Class      | Meaning                                                                            | Action                   |
| ---------- | ---------------------------------------------------------------------------------- | ------------------------ |
| `fix`      | A repository change resolves it.                                                   | Implement and verify it. |
| `owner`    | It needs a fact or a decision that only the user has.                              | Ask once, in one batch.  |
| `off-site` | The fix is outside the repository: a console, a dashboard, DNS, or other websites. | Report the exact step.   |
| `declined` | The current state is deliberate, or the check does not apply to this site type.    | Record the reason.       |

Audit the templates, not only the sampled pages. One template defect repeats on every page that uses it.

When the host supports subagents and the site has many templates, delegate read-only audit layers in parallel. Keep one
writer for each file during implementation.

### 4. Implement

Post the findings by class as a progress update. Ask the `owner` questions in the same update. Then implement every
`fix` finding without a separate approval step. Do not stop after the first high-impact fixes.

An unanswered `owner` question, a missing optional tool, or a host limit is not a reason to stop. Complete every fix
that does not depend on it. Post one short update when each layer is complete.

- Work in the audit order. Fix index blockers first.
- Define the site origin, name, description, and organization facts in one module. Derive metadata, canonical URLs,
  structured data, the sitemap, and agent files from it.
- Prefer one mechanism in a shared layout or helper to many edits in individual pages.
- Generate derived files during the build: the sitemap, `llms.txt`, Markdown versions of pages, and social images. A
  hand-written list becomes stale.
- Give every indexable template a unique title, a description, a canonical URL, social metadata, and the structured data
  that fits its content.
- Apply the content rules to existing copy within the limits of the contract. Mark a section that needs new facts as an
  `owner` finding.
- Add the agent-readiness files that apply to the site type. Record the others as `declined` with the reason.
- Follow the repository's conventions for code style and tests. Commit only when the user or the repository instructions
  authorize commits.

### 5. Verify

1. Rebuild the site and serve the production build.
2. Run the probe with the same arguments as the baseline. Compare the two reports check by check.
3. Account for every `fail` and `warn`. Resolve it, or record its class and the reason.
4. Parse every changed structured data block. Confirm that each claim appears in the visible page.
5. When a browser tool is available, open one page for each changed template in a rendered browser. Confirm that only
   the intended edits changed the visible page.
6. Run the repository's lint, type-check, test, and build commands for the changed files.

Repeat the audit for the changed layers until a pass finds no new `fix` finding. Verification that needs a deployment
remains `unverified`. Give the user the exact commands to run after the deployment.

### 6. Report

Lead with one outcome line:

- `### ✅ SEO overhaul verified — <n> fixed · <n> open` when each `fix` finding has a verified fix.
- `### ⚠️ SEO overhaul partial — <n> fixed · <n> unverified · <n> open` when fixes exist that no check could prove.
- `### 🔎 SEO audit — <n> findings` for an audit-only run.
- `### ⛔ SEO overhaul blocked — <reason>` when a required input is missing and no fix was possible.

Then include only the sections that have content:

- A `Check | Baseline | Final` table from the probe summaries. Keep local-build and deployed results in separate rows.
- The changes by layer, with file paths.
- `Issues and caveats`, grouped as `Resolved` and `Open`. Put each `owner` and `off-site` finding under `Open` with its
  next step. Report each item once.
- `After deployment`: the probe command for the production URL, the external scans, and the submissions that need the
  user's accounts. When the deployment challenges the probe, add the browser check from
  [Bot challenges](#bot-challenges).

The report must stand alone. Do not refer to earlier progress updates.

## Site Probe

`scripts/probe-site.ts` fetches one origin and a sample of its pages. It prints one JSON report. It needs Bun 1.4 or
later and no dependencies.

```sh
bun run <skill-dir>/scripts/probe-site.ts <url> [--page <path-or-url>]... [--sample <n>] [--timeout <ms>]
```

- The probe reads `robots.txt`, finds the sitemap, and samples pages from different top-level sections. Add `--page` for
  templates that the sample can miss.
- It fetches sitemap URLs from the probed origin. A local build whose sitemap lists production URLs therefore works.
- It reads the HTML before JavaScript runs. Most AI crawlers do the same. When the probe reports missing metadata or
  structured data on a client-rendered page, confirm the result in a rendered browser before you report it.
- Each check has an `id`, a `status`, and a `detail`. `fail` contradicts a documented requirement. `warn` is a probable
  improvement that needs judgment. `info` reports an optional or policy signal.
- The summary counts are not a score. Do not report them as one.
- The probe requests only URLs on the origin that you give it. It follows redirects, and it reads at most 2 MiB of each
  response. Exit code 0 means that it printed a report, 1 means that the origin is unreachable, and 2 means a usage
  error.

The probe does not measure performance, rendered layout, link quality, or content quality. Audit those layers from the
source and with the tools that the host provides.

## Bot Challenges

A firewall can answer a non-browser client with a challenge page in place of the site. The probe is a non-browser
client. For each challenged URL, its report describes the firewall, not the site.

- The probe reports the `site.bot-challenge` check first. A `warn` status lists the challenged paths. The detail of each
  affected check contains `bot challenge`.
- Record each affected check as `unverified`. A challenge status does not show a 404 response, a missing file, or a
  blocked crawler.
- A local production build has no firewall. Use the local report for the working tree. Use the deployed report only for
  the paths that the firewall did not challenge.

Read the challenged paths of the deployed site through Chromium:

1. Load the `chromium-browser` skill and follow its page ownership rules. Open the production origin in a new page. A
   browser usually passes an automatic challenge without input. When the challenge needs a person, follow the human gate
   rules of that skill.
2. Run `scripts/browser-fetch.js` in that page. Pass the file as the `sourcePath` of the evaluate tool, or pass the
   function verbatim. To read more paths, add them to `PATHS` in the copy that you pass.
3. Judge each returned row with the rule of the matching probe check. Record the result as browser evidence for the
   deployment, separate from the probe report.

The snippet sends its requests through the browser session. It needs no dependencies.

- It requests the home page, `robots.txt`, the sitemaps, an unknown path, the discovery files, and at most 10 pages from
  the sitemap.
- Each row in `responses` has the status, the content type, the redirect target, the title, and the `Link`, `Vary`, and
  `X-Robots-Tag` headers.
- `sameAsHome` marks a path that returns the home document. For the unknown path or a missing file, that result is an
  application shell fallback with status 200.
- `markdown` has the result of an `Accept: text/markdown` request for the home page and each sampled page. `htmlBody`
  marks an HTML body that the response labels as Markdown.

Limits and follow-up:

- When no browser tool is available, keep the affected checks `unverified`. Give the user the paths to check.
- Do not send the user agent of a crawler from a script. Do not copy cookies from the browser. Do not try other methods
  to pass the challenge without a browser.
- An external scanner is also a non-browser client. For a challenged site, its result describes the firewall.
- Report the challenge as an `off-site` finding. A crawler or an agent that the firewall does not verify receives the
  same challenge. Name the challenged paths that crawlers and agents need: `robots.txt`, the sitemap, the pages, their
  Markdown versions, the discovery files, and the assets that rendering needs. The fix is an allow rule for those paths
  in the host firewall, which needs the user's approval. After the user approves it, follow
  [firewall allow rules](references/implementation.md#firewall-allow-rules).
