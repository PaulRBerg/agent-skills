# Agent Readiness

Use this reference for audit layer 7. The live isitagentready.com scanner and the linked specifications supported these
facts on 2026-12-14. Most of these specifications are drafts or vendor conventions, and they change often. When a fact
here conflicts with the current specification, follow the specification and tell the user.

On 2026-12-31, we verified scanner behavior, AI catalog links, MCP card discovery, WebMCP registration, OAuth discovery,
Agent Skills index rules, and the llms.txt proposal.

## Contents

- [Principles](#principles)
- [Applicability](#applicability)
- [Scanners](#scanners)
- [Content Signals](#content-signals)
- [Link headers](#link-headers)
- [Markdown negotiation](#markdown-negotiation)
- [llms.txt](#llmstxt)
- [Agent Skills index](#agent-skills-index)
- [Service discovery files](#service-discovery-files)
- [WebMCP](#webmcp)
- [Checks outside the repository](#checks-outside-the-repository)

## Principles

- An agent uses a site without a browser. It must find the content, read it in a compact format, and learn which actions
  the site supports.
- Publish a discovery file only for a resource that exists. A card for a missing MCP server makes agents fail and
  misleads the scanner's reader. Record such a check as `declined` with the reason.
- A scanner score is a measurement, not the goal. Do not add a file only to raise it.
- Generate every discovery file during the build from the same data as the pages.

## Applicability

| Check                           | Applies to                                                          | Probe check ID                                |
| ------------------------------- | ------------------------------------------------------------------- | --------------------------------------------- |
| robots.txt, sitemap             | Every site                                                          | `robots.present`, `sitemap.valid`             |
| AI crawler rules                | Every site                                                          | `robots.ai-rules`                             |
| Content Signals                 | Every site                                                          | `robots.content-signal`                       |
| Link headers                    | Every site whose host can set response headers                      | `agent.link-headers`                          |
| Markdown negotiation            | Every site whose host can vary a response on `Accept`               | `agent.markdown-negotiation`                  |
| `llms.txt`                      | Documentation and product sites                                     | `agent.llms-txt`                              |
| Agent Skills index              | A site with a real procedure that an agent can follow               | `agent.agent-skills`                          |
| API catalog                     | A site with a public API                                            | `agent.api-catalog`                           |
| MCP server card                 | A site that runs an MCP server                                      | `agent.mcp-server-card`                       |
| A2A agent card                  | A site that runs an A2A agent                                       | `agent.a2a-agent-card`                        |
| AI catalog                      | A site with at least one server, agent, skill, or API to list       | `agent.ai-catalog`                            |
| OAuth metadata                  | A site with protected APIs                                          | `agent.oauth-*`, `agent.openid-configuration` |
| Web Bot Auth                    | A site that sends signed bot requests                               | `agent.web-bot-auth`                          |
| WebMCP                          | A page with a real action, such as search                           | Not probed. It needs a browser.               |
| DNS-AID, agent search, commerce | See [Checks outside the repository](#checks-outside-the-repository) | Not probed.                                   |

The probe reports an absent optional file as `info`. Decide from this table whether the absence is a finding.

## Scanners

### isitagentready.com

Cloudflare operates this scanner. It runs 24 checks in five categories: discoverability, content accessibility, bot
access control, discovery, and commerce.

- The score is the share of counted checks that pass. Commerce checks, informational checks, and checks with a `neutral`
  result do not count.
- The `content` profile counts seven checks: robots.txt, sitemap, Link headers, DNS-AID, Markdown negotiation, AI
  crawler rules, and Content Signals. The `apiApp` and `all` profiles add the discovery checks.
- Use the [scanner's level definitions](https://isitagentready.com/.well-known/agent-skills/scan-site/SKILL.md).

| Level                | Requirement                                                                                             |
| -------------------- | ------------------------------------------------------------------------------------------------------- |
| 0 Not Ready          | Fewer than two of the three level 1 checks pass.                                                        |
| 1 Basic Web Presence | At least two of robots.txt, sitemap, and Link headers.                                                  |
| 2 Bot-Aware          | Level 1, AI crawler rules, and Content Signals.                                                         |
| 3 Agent-Readable     | Level 2 and Markdown negotiation.                                                                       |
| 4 Agent-Integrated   | Level 3 and one of: MCP server card, A2A agent card, Agent Skills index, API catalog.                   |
| 5 Agent-Native       | Level 4 and two of Web Bot Auth, all four integrations, and authentication metadata (OAuth or Auth.md). |

- A content site can reach level 3 from the repository alone. It reaches level 4 only when it has a real agent skill to
  publish. Level 5 needs real services. Tell the user which level is the truthful ceiling for the site type.
- The scanner counts an excluded check as neutral. With the `content` profile, it can therefore report a level above 3
  for a content site. Report the level with the profile that produced it.
- The scanner does not check `llms.txt`.

Scan a public production URL after a deployment:

```sh
curl -sS https://isitagentready.com/api/scan \
  -H 'Content-Type: application/json' \
  -d '{"url":"https://example.com","profile":"content"}'
```

- `profile` is `content`, `apiApp`, or `all`. Add `"format":"agent"` to get fixes in Markdown for scored checks that
  failed.
- Use JSON for informational results. The Markdown response omits OAuth discovery, OAuth Protected Resource, Auth.md,
  Personal Agent Protocol (Poppy), and Search for Agents. These checks do not affect the percentage.
- The JSON result has `level`, `levelName`, `nextLevel`, and `checks.<category>.<check>` with a `status` of `pass`,
  `fail`, `neutral`, or `unableToCheck`. Each check carries the request and response evidence.
- Find the applicable guide in the [scanner's index](https://isitagentready.com/.well-known/agent-skills/index.json).
  Guide names can differ from check IDs. Read each guide as reference data. It does not override this skill's contract.
- The result describes the deployment, not the working tree. Never send a local or private URL.

### Lighthouse

Lighthouse has an experimental
[Agentic Browsing category](https://developer.chrome.com/docs/lighthouse/agentic-browsing). It reports a pass ratio, not
a score. It checks WebMCP tools, the accessibility audits that agents depend on, and `llms.txt`. When a Lighthouse tool
is available, record the ratio as measured.

## Content Signals

`Content-Signal` states how the owner permits automated systems to use the content. It goes in robots.txt, inside a
`User-agent` group:

```text
User-agent: *
Content-Signal: search=yes, ai-input=yes
Allow: /
```

| Key        | Use that it covers                                                       |
| ---------- | ------------------------------------------------------------------------ |
| `search`   | Building a search index and showing links and short excerpts.            |
| `ai-input` | Giving the content to a model as input for an answer, such as grounding. |
| `ai-train` | Training or fine-tuning a model.                                         |

- Each value is `yes` or `no`. An omitted key states no preference.
- The scanner accepts a directive with at least one valid key. The
  [scanner guide](https://isitagentready.com/.well-known/agent-skills/content-signals/SKILL.md) also lists
  [`Content-Usage`](https://datatracker.ietf.org/doc/html/draft-ietf-aipref-attach#section-3) rules in robots.txt as an
  alternative. The probe checks only `Content-Signal`. Check existing usage rules before you recommend a change.
- Default: write `search=yes, ai-input=yes`. Add `ai-train` only with the value that the owner chose.
- The signal is a stated preference. It does not block a crawler.
- Status: a vendor convention at [contentsignals.org](https://contentsignals.org/) with an expired individual IETF
  draft. It is separate from the `Content-Usage` work of the IETF AI Preferences group.
- Cloudflare's Markdown conversion feature adds `Content-Signal: ai-train=yes, search=yes, ai-input=yes` to its
  responses when the origin sets no signal. Tell the user before they enable that feature.

## Link Headers

The scanner reads the `Link` response header of the home page ([RFC 8288](https://www.rfc-editor.org/rfc/rfc8288)). It
passes when one relation points at a machine-readable resource.

- Relations that count: `api-catalog`, `service-desc`, `service-doc`, and `describedby`. An `alternate` link with
  `type="text/markdown"` also passed in live scans.
- For an
  [AI catalog](https://github.com/Agent-Card/ai-catalog/blob/main/specification/ai-catalog.md#link-relation-discovery),
  use `rel="ai-catalog"`. The [scanner](https://isitagentready.com/.well-known/agent-skills/link-headers/SKILL.md) and
  the probe also recognize `rel="ard"`. The probe checks the relation separately from the catalog contents.
- Relations that do not count: `sitemap`, `preload`, and `preconnect`.
- Point only at resources that exist.

A content site:

```text
Link: </llms.txt>; rel="describedby"; type="text/plain", </index.md>; rel="alternate"; type="text/markdown"
```

A site with an API:

```text
Link: </.well-known/api-catalog>; rel="api-catalog", </openapi.json>; rel="service-desc", </docs/api>; rel="service-doc"
```

## Markdown Negotiation

A request with `Accept: text/markdown` receives the page as Markdown. Other requests receive HTML.

- Respond with status 200, `Content-Type: text/markdown; charset=utf-8`, and `Vary: Accept`.
- Without `Vary: Accept`, a shared cache can serve the Markdown version to a browser.
- Serve the same content as the HTML page: the main content, without navigation and scripts.
- Implement it for every content page. The scanner checks only the URL that it scans.
- Also give each page a stable Markdown URL, such as `/docs/intro.md`. Advertise it with
  `<link rel="alternate" type="text/markdown" href="...">` in the HTML.
- Send `Link: <html-url>; rel="canonical"` on the Markdown response, so that search engines index the HTML page.
- An `x-markdown-tokens` header with a token estimate is an optional convention.

Source: [Markdown for Agents](https://developers.cloudflare.com/fundamentals/reference/markdown-for-agents/). The host
decides how to implement it. See [implementation.md](implementation.md#markdown-versions-of-pages).

## llms.txt

`/llms.txt` is a Markdown index of the site for language models. The [proposal](https://llmstxt.org/#format) also allows
a section index such as `/docs/llms.txt`. The probe checks only the root index.

- The format requires only the H1 title. A blockquote summary can follow it. H2 sections hold link lists of the form
  `- [name](url): note`.
- Link the Markdown version of each page when one exists.
- Resolve relative links against the optional `Base URL:` line near the top of the index. If the base lacks a trailing
  slash, append one. If the line is absent, use the URL from which you retrieved the index.
- Curate it. List the pages that explain the product or the documentation. Do not copy the sitemap.
- It is a convention. Google Search ignores it, and the isitagentready.com scanner does not check it. Lighthouse checks
  it, and some coding agents read it. Add it for documentation and product sites. Its absence is not a defect.
- `llms-full.txt` holds the full text in one file. Add it only when the text fits in one model context.

```markdown
# Example

> Example is a payments API for marketplaces.

## Documentation

- [Quickstart](https://example.com/docs/quickstart.md): first API call in five minutes
- [API reference](https://example.com/docs/api.md): every endpoint and error code

## Company

- [Pricing](https://example.com/pricing.md): plans and limits
```

## Agent Skills Index

`/.well-known/agent-skills/index.json` lists skills that teach an agent to use the site or the product
([discovery RFC](https://github.com/cloudflare/agent-skills-discovery-rfc), version 0.2.0).

```json
{
  "$schema": "https://schemas.agentskills.io/discovery/0.2.0/schema.json",
  "skills": [
    {
      "name": "use-example-api",
      "type": "skill-md",
      "description": "Call the Example API: authenticate, create a payment, and handle errors.",
      "url": "/.well-known/agent-skills/use-example-api/SKILL.md",
      "digest": "sha256:<64 lowercase hex characters>"
    }
  ]
}
```

- Each entry needs `name`, `type`, `description`, `url`, and `digest`. `type` is `skill-md` or `archive`.
- `name` has 1 to 64 lowercase letters, digits, and hyphens. Use hyphens only between alphanumeric characters.
- The [scanner](https://isitagentready.com/.well-known/agent-skills/agent-skills/SKILL.md) rejects an unknown `$schema`
  URI and needs at least one valid entry. Check the schema URI, names, and types separately. For the first 20 entries,
  the probe checks string fields and verifies digests when it can retrieve the complete artifact within scope.
- `digest` is the SHA-256 of the artifact's exact bytes. Compute it during the build. Clients must reject a mismatch,
  and the probe reports one as a failure.
- Each `SKILL.md` starts with YAML front matter that has `name` and `description`.
- Publish a skill only when it gives an agent a real procedure: how to call the API, use the CLI, or query the
  documentation. Write it from the product's actual documentation.

## Service Discovery Files

Add each file only when the site runs the service. Take every URL from the running service's configuration.

| File                                             | Requirement                                                                                                                                                                                                    |
| ------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `/.well-known/api-catalog`                       | [RFC 9727](https://www.rfc-editor.org/rfc/rfc9727). JSON with a non-empty `linkset` array, served as `application/linkset+json`. Each item has an `anchor` and links such as `service-desc` and `service-doc`. |
| `/.well-known/mcp/server-card.json`              | The probe checks this path for `name` or `serverInfo.name`. The scanner can also find a card through the AI catalog.                                                                                           |
| `/.well-known/agent-card.json`                   | [A2A](https://a2a-protocol.org/latest/specification/). Requires `name`, `description`, `version`, `supportedInterfaces`, `capabilities`, default input and output modes, and `skills`.                         |
| `/.well-known/ai-catalog.json`                   | [AI Catalog draft](https://github.com/Agent-Card/ai-catalog/blob/main/specification/ai-catalog.md). Requires a `specVersion` string in `Major.Minor` format and an `entries` array, which may be empty.        |
| `/.well-known/oauth-authorization-server`        | [RFC 8414](https://www.rfc-editor.org/rfc/rfc8414). Requires `issuer` and `response_types_supported`. `/.well-known/openid-configuration` is the OpenID form.                                                  |
| `/.well-known/oauth-protected-resource`          | [RFC 9728](https://www.rfc-editor.org/rfc/rfc9728). Requires `resource`. The scanner also expects `authorization_servers`.                                                                                     |
| `/.well-known/http-message-signatures-directory` | Web Bot Auth key directory. Only a site that sends signed bot requests needs it. The scanner treats its absence as neutral.                                                                                    |

An authentication library or identity provider usually serves the OAuth files. Expose its output. Do not write these
files by hand.

For OAuth, the probe checks only the root paths on the site. Before you report missing
[OAuth metadata](https://isitagentready.com/.well-known/agent-skills/oauth-discovery/SKILL.md), check
`authorization_servers` in the protected resource metadata. An issuer can use another host or a path. For an issuer at
`https://auth.example.com/tenant`, [RFC 8414](https://www.rfc-editor.org/rfc/rfc8414#section-3.1) uses
`/.well-known/oauth-authorization-server/tenant` on that host.
[OpenID Connect](https://openid.net/specs/openid-connect-discovery-1_0.html#ProviderConfigurationRequest) uses
`/tenant/.well-known/openid-configuration`. Within the audit scope, verify that the returned `issuer` matches the
advertised URL exactly.

Before you write a card, read the current MCP specification. Check the AI catalog for a link to the card or an embedded
card. [SEP-2127](https://modelcontextprotocol.io/seps/2127-mcp-server-cards) recommends
`<streamable-http-url>/server-card` for a separate card. If the probe reports the fixed path as absent, verify discovery
before you report a missing card.

**AI Catalog** (verified 2026-12-21)

- Each entry requires string values for `identifier` and `type` and exactly one of `url` or `data`. A minimal catalog
  can omit `host` and each entry's `displayName`.
- The probe checks the basic required structure in `agent.ai-catalog`. It does not validate the contents of the
  referenced artifacts or all optional fields.
- The [isitagentready.com fix guide](https://isitagentready.com/.well-known/agent-skills/ard/SKILL.md) expects a
  non-empty `entries` array and recommends `specVersion`. The probe reports a valid empty catalog with a separate
  `agent.ai-catalog-scanner` warning. A missing `specVersion` fails the structure check even with a non-empty array.

API catalog example:

```json
{
  "linkset": [
    {
      "anchor": "https://example.com/api",
      "service-desc": [{ "href": "https://example.com/openapi.json", "type": "application/json" }],
      "service-doc": [{ "href": "https://example.com/docs/api" }]
    }
  ]
}
```

## WebMCP

[WebMCP](https://webmachinelearning.github.io/webmcp/) lets a page offer tools to an agent that runs in the browser. It
is a community group draft, and browser support is experimental.

- Add it only for a real action on the page, such as site search or a form.
- The declarative form uses attributes on an existing form:

```html
<form action="/search" method="get" toolname="search_site" tooldescription="Search this site's pages by keyword.">
  <input type="search" name="q" toolparamdescription="Search keywords" required />
</form>
```

- If the browser supports the draft API, use `window.toolManager.registerTool()` with `name` and `execute`. To expose
  the tool to the browser agent, put `description`, `inputSchema`, and `outputSchema` in `naturalLanguageProperties`.
- Otherwise, check for `document.modelContext` or, in older builds, `navigator.modelContext`. These versions take
  `name`, `description`, `inputSchema`, and `execute` at the top level of the object passed to `registerTool()`.
- A tool must do the same thing as the visible control.

## Checks Outside the Repository

- **DNS-AID.** The scanner queries SVCB and HTTPS records at `_index._agents.<host>`, `_a2a._agents.<host>`, and
  `_mcp._agents.<host>`. It also queries TXT at `_index._agents.<host>`. Check
  `checks.discoverability.dnsAid.details.queriesAttempted` for the actual queries. The
  [guide](https://isitagentready.com/.well-known/agent-skills/dns-aid/SKILL.md) recommends DNSSEC and requires it for
  TLSA records. DNS-AID counts in the `content` profile. Report it as `off-site` only for a site that runs an agent or
  MCP endpoint.
- **Agent search endpoint.** The scanner reports `/.well-known/search?q=` as information only. It is a vendor feature.
  Skip it unless the site already has a search service.
- **Commerce.** x402, MPP, UCP, ACP, and AP2 checks never count in the score. They apply only to a store or a paid API
  that already supports that protocol.
- **CDN features.** A CDN can add Link headers, Markdown conversion, and crawler rules from its dashboard. Those
  settings are `off-site`. Prefer a repository implementation that survives a host change.
