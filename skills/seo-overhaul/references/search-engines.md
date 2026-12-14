# Search Engine Checklist

Use this reference for audit layers 1 to 3. The linked sources supported these facts on 2026-12-14. When a fact here
conflicts with the current source, follow the source and tell the user.

## Contents

- [Evidence order](#evidence-order)
- [Crawl and index](#crawl-and-index)
- [Rendering and performance](#rendering-and-performance)
- [Metadata and previews](#metadata-and-previews)
- [Links and images](#links-and-images)
- [Change notification](#change-notification)
- [Obsolete advice](#obsolete-advice)

## Evidence Order

Rank evidence in this order: official engine documentation, controlled experiments, large observational studies, vendor
case studies. Do not present lower-ranked evidence as a requirement. Do not invent weights for ranking factors.

## Crawl and Index

Google can index a page when three conditions hold. The crawler is not blocked. The page returns HTTP 200. The page has
indexable content. See
[Google's technical requirements](https://developers.google.com/search/docs/essentials/technical).

### robots.txt

- Serve `/robots.txt` as `text/plain` with status 200.
- Crawlers read a 4xx response as "no restrictions". They read a 5xx response as "disallow the whole site"
  ([RFC 9309](https://www.rfc-editor.org/rfc/rfc9309)).
- A group that names a crawler replaces the `*` group for that crawler. Repeat the shared rules in each named group.
- The longest matching rule wins. `Allow` wins a tie.
- robots.txt controls crawling, not indexing. A disallowed URL can stay in the index. To remove a page, use `noindex`
  and leave the page crawlable. The crawler must fetch the page to read the directive.
- Do not disallow the CSS, JavaScript, or image paths that pages need for rendering.
- List each sitemap with an absolute `Sitemap:` URL.

### Status codes

- Return 404 or 410 for a missing page. A 200 response with error content is a soft 404.
- A single-page application that returns its shell for every path fails this rule. Configure the host to return 404 for
  unknown routes, or prerender the routes.
- Google may not render a page that returns a status other than 200.

### Canonical URLs

Source:
[Google canonicalization](https://developers.google.com/search/docs/crawling-indexing/consolidate-duplicate-urls).

- Choose one form for every URL: protocol, host, trailing slash, letter case, and index file. Redirect the other forms
  to it permanently.
- Use that form in canonical tags, sitemap entries, internal links, `og:url`, and structured data.
- Give each indexable page a self-referencing canonical with an absolute URL. Put the link element in `<head>`.
- Put the canonical in the server HTML. Do not let JavaScript change it.
- Use the HTML element or the HTTP `Link` header, not both.
- Do not use a URL fragment as a canonical. Do not use robots.txt or `noindex` to choose a canonical.
- Signal strength, strongest first: a permanent redirect, `rel="canonical"`, sitemap inclusion.
- A canonical that points to a loopback or staging origin is a defect. Derive the origin from the site configuration.

### Redirects

Source: [Google redirects](https://developers.google.com/search/docs/crawling-indexing/301-redirects).

| Mechanism                             | Google reads it as                                      |
| ------------------------------------- | ------------------------------------------------------- |
| 301, 308, meta refresh with 0 seconds | Permanent                                               |
| 302, 303, 307, delayed meta refresh   | Temporary                                               |
| JavaScript `location` change          | Permanent, but use it only when no server option exists |

Define redirects in the host or framework configuration. Link to the final URL in internal links.

### Sitemaps

Sources: [build a sitemap](https://developers.google.com/search/docs/crawling-indexing/sitemaps/build-sitemap) and
[large sitemaps](https://developers.google.com/search/docs/crawling-indexing/sitemaps/large-sitemaps).

- Generate the sitemap from the route or content source during the build.
- List only canonical, indexable URLs that return 200. Use absolute URLs on the production origin.
- A file holds at most 50,000 URLs and 50 MB uncompressed. Use a sitemap index for more. An index cannot list another
  index.
- Google and Bing use `<lastmod>` only when it is accurate. Set it from the real content change time, not from the build
  time. Both engines ignore `<priority>` and `<changefreq>`. Omit them.
- Declare locale versions with one method: `hreflang` links in the page, an HTTP `Link` header, or `xhtml:link` entries
  in the sitemap.

### Robots directives

Source: [robots meta tag](https://developers.google.com/search/docs/crawling-indexing/robots-meta-tag).

- Google supports `noindex`, `nofollow`, `none`, `nosnippet`, `max-snippet`, `max-image-preview`, `max-video-preview`,
  `indexifembedded`, `notranslate`, `noimageindex`, and `unavailable_after`. It ignores `noarchive` and `nocache`.
- When directives conflict, the most restrictive directive wins.
- `nosnippet` and `max-snippet` also limit how much content Google's AI features can use as direct input.
- `data-nosnippet` works on `span`, `div`, and `section` elements only.
- A `noindex` in the initial HTML can stop rendering. JavaScript cannot remove it later.
- Use `max-image-preview:large` when the owner wants large image previews.

### Environment guards

- Find every place that emits `noindex` or `Disallow: /` for staging or preview builds. Prove that the production build
  does not emit them.
- Keep preview and staging hosts out of the index with an `X-Robots-Tag: noindex` header on those hosts.
- A page that the sitemap lists must not be `noindex`.

### Pagination and locale versions

- Give each paginated page a unique URL and a self-referencing canonical. Do not point every page at page 1. Link the
  pages with `<a href>`. Google does not use `rel="next"` or `rel="prev"`
  ([pagination](https://developers.google.com/search/docs/specialty/ecommerce/pagination-and-incremental-page-loading)).
- Each locale version must list every version, including itself. The links must be bidirectional, or Google ignores
  them. Use fully qualified URLs and add `x-default`
  ([localized versions](https://developers.google.com/search/docs/specialty/international/localized-versions)).
- A `hreflang` value is an ISO 639-1 language with an optional ISO 3166-1 alpha-2 region. A region alone is invalid.

## Rendering and Performance

Source:
[JavaScript SEO basics](https://developers.google.com/search/docs/crawling-indexing/javascript/javascript-seo-basics).

- Google renders JavaScript in a queue after the first crawl. A
  [2024 measurement by Vercel](https://vercel.com/blog/the-rise-of-the-ai-crawler) found that the crawlers of OpenAI,
  Anthropic, Perplexity, Meta, and ByteDance did not execute JavaScript.
- Put the main content, title, description, canonical, robots directives, and structured data in the server HTML. Prefer
  static generation or server rendering for every indexable route.
- Google labels dynamic rendering a deprecated workaround. Do not add it.
- Use `<a href>` for navigation and the History API for routing. Crawlers do not click buttons or follow fragments.
- Googlebot reads the first 2 MB of an HTML file. Keep large inline data out of the document.
- Keep content visible without a click. Content behind tabs or accordions is less likely to get a deep link in results.

Core Web Vitals use the 75th percentile of real visits
([Google](https://developers.google.com/search/docs/appearance/core-web-vitals)):

| Metric                          | Good     | Poor     |
| ------------------------------- | -------- | -------- |
| Largest Contentful Paint (LCP)  | ≤ 2.5 s  | > 4.0 s  |
| Interaction to Next Paint (INP) | ≤ 200 ms | > 500 ms |
| Cumulative Layout Shift (CLS)   | ≤ 0.1    | > 0.25   |

Local tools give laboratory values, not these field values. Fix the causes that the source shows:

- LCP: an unoptimized or lazy-loaded hero image, render-blocking CSS or scripts, late-discovered fonts, slow server
  responses. Give the LCP image explicit dimensions and high fetch priority. Do not lazy-load it.
- CLS: images, embeds, and ads without reserved dimensions, late-injected banners, and font swaps that change layout.
- INP: large hydration work, long tasks in event handlers, and third-party scripts on the main thread.

Use the framework's image and font components when they exist. Record a performance change only with a measurement
before and after it.

## Metadata and Previews

### Titles

Source: [title links](https://developers.google.com/search/docs/appearance/title-link).

- Give every page one unique, descriptive `<title>` that matches the page's main heading.
- Google has no character limit. It truncates the display to the device width. Put the distinguishing words first.
- Google rewrites titles that are empty, boilerplate, inaccurate, or repetitive. Name the site once, at the end.
- Build titles from one template per page type.

### Descriptions

Source: [snippets](https://developers.google.com/search/docs/appearance/snippet).

- Give every indexable page a unique meta description that summarizes that page. Google has no length limit.
- Code may generate a description from page data. A keyword list is not a description.
- Google uses the description only when it describes the page better than the page text.

### Site name and favicon

- Put `WebSite` structured data on the home page with `name` and `url`. Add `og:site_name`. Google supports one site
  name for each domain or subdomain ([site names](https://developers.google.com/search/docs/appearance/site-names)).
- Link a square favicon from the home page with `<link rel="icon">`. Use an image larger than 48×48 pixels that image
  crawlers can fetch ([favicons](https://developers.google.com/search/docs/appearance/favicon-in-search)).

### Document basics

- Set `<html lang>` to the page language. Set a viewport meta tag. Declare UTF-8.
- Use one `<h1>` that states the page topic. Keep the heading levels in order.

### Social previews

- Set `og:title`, `og:type`, `og:image`, and `og:url` on every page. The [Open Graph protocol](https://ogp.me/) requires
  these four. Also set `og:description` and `og:site_name`.
- Use an absolute `og:image` URL. Use an image of 1200×630 pixels and set `og:image:width`, `og:image:height`, and
  `og:image:alt`.
- Set `twitter:card` to `summary_large_image` for a large preview on X. X reads the Open Graph tags for the other
  values.
- Platforms cache preview images by URL. Change the image URL when the image changes.
- Generate a preview image for each page from its title when the framework supports generated images.

## Links and Images

- Make every indexable page reachable through `<a href>` links from other pages. Find orphan pages by comparing the
  route inventory with the link graph.
- Use link text that names the target. Replace "click here" and bare URLs.
- Link related pages to each other in the body content. Add breadcrumb navigation on deep pages.
- Give every content image an `alt` text that describes it. Give decorative images an empty `alt`.
- Give every image `width` and `height` attributes. Serve responsive sizes in a modern format.
- Fix internal links that redirect or return 404.

## Change Notification

[IndexNow](https://www.indexnow.org/documentation) notifies Bing, Yandex, Naver, Seznam, Yep, and Amazon about changed
URLs. Google is not on the participant list.

- The key is 8 to 128 characters from `a-z`, `A-Z`, `0-9`, and `-`. Host it at `https://<host>/<key>.txt`.
- Submit one URL with `GET https://api.indexnow.org/indexnow?url=<url>&key=<key>`. Submit up to 10,000 URLs with a JSON
  `POST` that contains `host`, `key`, and `urlList`.
- Submit only URLs that changed.

Adding the key file and a deploy hook is a repository change. Each submission is an external write that needs the user's
approval. Sitemap submission and site verification in search consoles are `off-site` steps.

## Obsolete Advice

Do not implement these items. Popular guides still list them.

| Advice                                              | Current state                                                |
| --------------------------------------------------- | ------------------------------------------------------------ |
| `<meta name="keywords">`                            | Google does not use it.                                      |
| Sitemap `<priority>` and `<changefreq>`             | Google and Bing ignore them.                                 |
| `rel="next"` and `rel="prev"`                       | Google does not use them.                                    |
| Fixed title and description character counts        | No limit exists. Length is a display heuristic only.         |
| A required word count or keyword density            | Google states that it has no preferred length.               |
| Dynamic rendering for crawlers                      | Deprecated workaround.                                       |
| A new date without a real content change            | Google lists it as a warning sign of search-first content.   |
| Exact-match keywords in every heading and file name | Write for the reader. Keyword stuffing violates spam policy. |
