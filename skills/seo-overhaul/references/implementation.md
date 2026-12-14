# Implementation

Use this reference to place each fix in the detected framework and host. The linked documentation supported these facts
on 2026-12-14. Framework APIs change between major versions. Read the installed version from the lockfile. Then confirm
each API in the framework's documentation for that version before you use it.

## Contents

- [Detect the stack](#detect-the-stack)
- [Framework primitives](#framework-primitives)
- [Common defects](#common-defects)
- [Site identity module](#site-identity-module)
- [Response headers and negotiation](#response-headers-and-negotiation)
- [Markdown versions of pages](#markdown-versions-of-pages)
- [Generated agent files](#generated-agent-files)
- [Header verification](#header-verification)

## Detect the Stack

| Evidence in the repository                                    | Conclusion                              |
| ------------------------------------------------------------- | --------------------------------------- |
| `next.config.*` and an `app/` directory                       | Next.js App Router                      |
| `astro.config.*`                                              | Astro                                   |
| `nuxt.config.*`                                               | Nuxt                                    |
| `svelte.config.*` with `@sveltejs/kit`                        | SvelteKit                               |
| `react-router.config.*` or `@remix-run/*` packages            | React Router or Remix                   |
| `docusaurus.config.*`                                         | Docusaurus                              |
| `.vitepress/config.*`                                         | VitePress                               |
| `hugo.toml`, `hugo.yaml`, or a `config.toml` with `baseURL`   | Hugo                                    |
| `eleventy.config.*` or `.eleventy.js`                         | Eleventy                                |
| A bundler configuration and one `index.html` with a root node | Client-rendered single-page application |
| `vercel.json` or a `.vercel` directory                        | Vercel                                  |
| `wrangler.*`, `_headers`, or `_redirects`                     | Cloudflare Pages or Workers             |
| `netlify.toml`                                                | Netlify                                 |
| `CNAME` with a Pages deploy workflow                          | GitHub Pages                            |
| A server or proxy configuration file                          | Self-hosted server                      |

Confirm each conclusion from the build scripts and the deploy configuration. A repository can hold more than one site.

## Framework Primitives

| Framework             | Page metadata                                         | Sitemap                                   | robots.txt                           | Structured data                                          | Documentation                                                                  |
| --------------------- | ----------------------------------------------------- | ----------------------------------------- | ------------------------------------ | -------------------------------------------------------- | ------------------------------------------------------------------------------ |
| Next.js App Router    | `metadata` or `generateMetadata`, with `metadataBase` | `app/sitemap.ts`                          | `app/robots.ts`                      | A JSON-LD script in the page or layout                   | [Metadata](https://nextjs.org/docs/app/getting-started/metadata-and-og-images) |
| Astro                 | `<head>` in a shared layout                           | `@astrojs/sitemap`, which needs `site`    | A `src/pages/robots.txt.ts` endpoint | A JSON-LD script in the layout                           | [Sitemap](https://docs.astro.build/en/guides/integrations-guide/sitemap/)      |
| Nuxt                  | `useSeoMeta` and `useHead`                            | `@nuxtjs/sitemap`                         | `@nuxtjs/robots`                     | `nuxt-schema-org`                                        | [SEO and meta](https://nuxt.com/docs/4.x/getting-started/seo-meta)             |
| SvelteKit             | `<svelte:head>` with data from `load`                 | A `sitemap.xml/+server` route             | A static file or a `+server` route   | A JSON-LD script in `<svelte:head>`                      | [SEO](https://svelte.dev/docs/kit/seo)                                         |
| React Router or Remix | The route `meta` export                               | A resource route                          | A resource route or a public file    | A `script:ld+json` entry in `meta`                       | [Meta](https://reactrouter.com/how-to/meta)                                    |
| Docusaurus            | Front matter and `<Head>`                             | The sitemap plugin in the classic preset  | `static/robots.txt`                  | `<Head>` or `headTags`                                   | [SEO](https://docusaurus.io/docs/seo)                                          |
| VitePress             | Front matter `head` and `transformHead`               | The `sitemap` option with `hostname`      | `public/robots.txt`                  | `head` entries                                           | [Sitemap](https://vitepress.dev/guide/sitemap-generation)                      |
| Hugo                  | Templates and front matter                            | Built in                                  | `enableRobotsTXT` with a template    | A custom partial. The embedded template emits microdata. | [Templates](https://gohugo.io/templates/embedded/)                             |
| Eleventy              | The layout `<head>` and the data cascade              | A template with `permalink: /sitemap.xml` | A passthrough file or a template     | A JSON-LD script in the layout                           | [Eleventy](https://www.11ty.dev/docs/)                                         |
| Static HTML           | Tags in each file                                     | A generated XML file                      | A `/robots.txt` file                 | A JSON-LD script in each file                            | [Google](https://developers.google.com/search/docs)                            |

- Generate social images with the framework's image route when one exists, such as `opengraph-image` in Next.js.
- A robots primitive with a fixed schema cannot emit `Content-Signal`. In that case, serve robots.txt from a text route
  or a static file.
- Prefer the official or most-used integration that the framework documents. Check its maintenance before you add it.

## Common Defects

Check these first for the detected framework. Each one is a template defect that affects many pages.

- **No production origin.** The site setting is absent, so canonical URLs, social image URLs, or the sitemap use a
  relative path or a loopback origin. Examples: `metadataBase` in Next.js, `site` in Astro, `baseURL` in Hugo,
  `hostname` in VitePress.
- **Content rendered only in the browser.** A page fetches its content in a client effect, or a component runs only on
  the client. The server HTML is then empty. Move the fetch to the server or prerender the route.
- **A client-rendered single-page application.** Every route returns one shell with status 200. Add prerendering or
  server rendering through the bundler's documented option. A framework migration changes the stack. Record it as an
  `owner` finding.
- **Dynamic routes without metadata.** A route with parameters has no metadata function. Every page then shares one
  title.
- **Inconsistent trailing slashes.** The router, the canonical tags, and the sitemap disagree about the final slash.
- **Metadata that streams late.** Some frameworks stream metadata after the first bytes. Confirm that crawlers receive
  it in the initial HTML.
- **A catch-all route that returns 200.** Unknown paths render a "not found" page with status 200. Return 404.
- **Indexable preview hosts.** Preview deployments serve the same pages without `noindex`.

## Site Identity Module

Create one module that exports the facts that every layer needs. Derive all other output from it.

- The production origin and the canonical URL builder, including the trailing-slash rule.
- The site name, the default description, the language, and the default social image.
- The organization facts for structured data: name, logo, profiles, and contact points.
- The owner's crawler policy: the Content Signal values and the crawlers to disallow.

Read the origin from the framework's site setting. A preview build must still emit canonical URLs on the production
origin. Reuse an existing configuration module in place of a new one.

## Response Headers and Negotiation

Link headers need a host that sets response headers. Markdown negotiation needs a host that can select a response from
the `Accept` request header.

| Host                         | Static response headers                       | Negotiation on `Accept`                                                              | Documentation                                                               |
| ---------------------------- | --------------------------------------------- | ------------------------------------------------------------------------------------ | --------------------------------------------------------------------------- |
| Vercel                       | `headers` in `vercel.json`                    | `rewrites` in `vercel.json` with a `has` condition of type `header` and key `accept` | [vercel.json](https://vercel.com/docs/project-configuration/vercel-json)    |
| Cloudflare Pages and Workers | A `_headers` file in the output directory     | A Worker or a Pages Function. `_headers` cannot read request headers.                | [Headers](https://developers.cloudflare.com/workers/static-assets/headers/) |
| Netlify                      | `_headers` or `[[headers]]` in `netlify.toml` | An Edge Function. Redirect rules cannot match the `Accept` header.                   | [Headers](https://docs.netlify.com/manage/routing/headers/)                 |
| GitHub Pages                 | Not available                                 | Not available                                                                        | None                                                                        |
| Next.js server               | `headers()` in the Next.js configuration      | A rewrite in `proxy.ts`, which earlier versions name `middleware.ts`                 | [Proxy](https://nextjs.org/docs/app/api-reference/file-conventions/proxy)   |
| Astro with on-demand routes  | The host's mechanism                          | `onRequest` in `src/middleware`. Prerendered pages need the host's mechanism.        | [Middleware](https://docs.astro.build/en/guides/middleware/)                |
| Self-hosted server or proxy  | The server configuration                      | A rule on the `Accept` header in the server configuration                            | The server's documentation                                                  |

- Static header rules of Cloudflare and Netlify apply to static files only, not to function responses.
- On a host without custom headers, implement only the file-based checks. Record Link headers and negotiation as
  `declined`, and name the host limit as the reason.
- A CDN dashboard can add headers in front of any host. That change is `off-site`.

Negotiation rules:

1. Select Markdown when the `Accept` header lists `text/markdown` and does not give `text/html` a higher quality value.
2. Select HTML for every other request, and when the page has no Markdown version.
3. Add `Vary: Accept` to both the HTML response and the Markdown response.
4. Return status 200 and `Content-Type: text/markdown; charset=utf-8` for Markdown.

## Markdown Versions of Pages

Emit one Markdown file for each content page during the build.

- **Source.** When the content source is Markdown or MDX, write the Markdown from that source after the build resolves
  components and includes. Otherwise, convert the main content element of the built HTML.
- **Location.** Write `<route>.md` beside each page, and `/index.md` for the home page. The negotiation rule maps a
  route to this file.
- **Content.** Start with the page title as an H1. Keep the body text, headings, lists, tables, code, and links. Remove
  navigation, footers, banners, and scripts. Write absolute links.
- **Parity.** The Markdown must state the same content as the HTML page. A different version for agents is cloaking.
- **Indexing.** Keep the Markdown files out of the sitemap. Send `Link: <html-url>; rel="canonical"` with each one.
- **Discovery.** Add `<link rel="alternate" type="text/markdown">` to the HTML page, and link the files from `llms.txt`.

Add a conversion library only when the content source is not Markdown. Choose one that the build runtime already
supports.

## Generated Agent Files

Create these files in a build step, from the same content data as the pages:

- **Sitemap.** List canonical URLs. Take `lastmod` from the content's real change date, such as front matter or the last
  commit that touched the file.
- **`llms.txt`.** Group the content pages by section. Use the site identity for the title and summary. Link the Markdown
  version of each page.
- **Agent Skills index.** Read each published `SKILL.md`, compute `sha256` over its bytes, and write
  `/.well-known/agent-skills/index.json`. Run this step after every step that changes a skill file.
- **robots.txt.** Emit the rules and the Content Signal from the site identity module, with the absolute sitemap URL.

Check that the host serves `/.well-known/` paths. Some static generators skip directories that start with a dot. Serve
JSON files in that directory as `application/json` unless the specification names another type.

## Header Verification

Run these commands against the local production build, and against the deployment later:

```sh
curl -sS -D - -o /dev/null http://localhost:<port>/
curl -sS -D - -o /dev/null -H 'Accept: text/markdown' http://localhost:<port>/
curl -sS -D - -o /dev/null http://localhost:<port>/.well-known/api-catalog
```

- The first response must be HTML with the `Link` header and `Vary: Accept`.
- The second response must be `text/markdown` with `Vary: Accept`.
- The third response shows the content type of a discovery file.

A static preview server does not apply host configuration files. Use the host's local emulator when one exists.
Otherwise these checks remain `unverified` until a deployment.
