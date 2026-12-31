import { afterAll, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import path from "node:path";

const script = path.resolve(import.meta.dir, "../../skills/seo-overhaul/scripts/probe-site.ts");
const snippet = readFileSync(
  path.resolve(import.meta.dir, "../../skills/seo-overhaul/scripts/browser-fetch.js"),
  "utf8",
);

type Check = { id: string; status: string; detail: string };
type Report = { summary: Record<string, number>; site: Check[]; pages: { url: string; checks: Check[] }[] };

const text = (body: string, type = "text/plain", headers: Record<string, string> = {}) =>
  new Response(body, { headers: { "content-type": type, ...headers } });
const sha256 = (body: string) => `sha256:${new Bun.CryptoHasher("sha256").update(body).digest("hex")}`;

const goodHead = (slug: string) => `
  <title>Fixture ${slug}</title>
  <meta name="description" content="Description for ${slug}">
  <meta name="viewport" content="width=device-width">
  <link rel="canonical" href="https://fixture.example/${slug}">
  <link rel="alternate" type="text/markdown" href="https://fixture.example/${slug}.md">
  <meta property="og:title" content="Fixture ${slug}">
  <meta property="og:description" content="Description for ${slug}">
  <meta property="og:image" content="https://fixture.example/og.png">
  <meta property="og:url" content="https://fixture.example/${slug}">
  <meta property="og:type" content="website">
  <meta name="twitter:card" content="summary_large_image">
  <script type="application/ld+json">{"@context":"https://schema.org","@graph":[{"@type":"WebSite"},{"@type":["Article","TechArticle"]}]}</script>`;
const goodBody = `<h1>Heading</h1><img src="/a.png" alt="A"><p>${"word ".repeat(80)}</p>`;
const skill = "---\nname: use-fixture\ndescription: Use the fixture site.\n---\n\n# Use Fixture\n";

// A site that serves production URLs in its sitemap and discovery files, as a local production build does.
const good = Bun.serve({
  port: 0,
  fetch(request) {
    const { pathname } = new URL(request.url);
    if (pathname === "/robots.txt") {
      return text(
        [
          "User-agent: *",
          "Content-Signal: search=yes, ai-input=yes",
          "Allow: /",
          "",
          "User-agent: GPTBot",
          "User-agent: __usage_ai-training",
          "Disallow: /",
          "",
          "Sitemap: https://fixture.example/sitemap.xml",
        ].join("\n"),
      );
    }
    if (pathname === "/sitemap.xml") {
      const urls = ["", "blog/post", "docs/intro"].map(
        (slug) => `<url><loc>https://fixture.example/${slug}</loc><lastmod>2026-01-01</lastmod></url>`,
      );
      return text(`<?xml version="1.0"?><urlset>${urls.join("")}</urlset>`, "application/xml");
    }
    if (pathname === "/llms.txt") return text("# Fixture\n\n> Summary\n");
    if (pathname === "/.well-known/agent-skills/use-fixture/SKILL.md") return text(skill, "text/markdown");
    if (pathname === "/.well-known/agent-skills/index.json") {
      const url = "https://fixture.example/.well-known/agent-skills/use-fixture/SKILL.md";
      const entry = { name: "use-fixture", type: "skill-md", description: "Use the site.", url, digest: sha256(skill) };
      return Response.json({ skills: [entry] });
    }
    if (pathname === "/.well-known/api-catalog") {
      return text(JSON.stringify({ linkset: [{ anchor: "https://fixture.example/api" }] }), "application/linkset+json");
    }
    if (!["/", "/blog/post", "/docs/intro", "/encoding-only"].includes(pathname)) return notFound();
    if (request.headers.get("accept") === "text/markdown") {
      const vary = pathname === "/encoding-only" ? "Accept-Encoding" : "Accept-Encoding, aCcEpT, Origin";
      return text("# Fixture\n", "text/markdown; charset=utf-8", { vary });
    }
    const html = `<!doctype html><html lang="en"><head>${goodHead(pathname.slice(1))}</head><body>${goodBody}</body></html>`;
    return text(html, "text/html; charset=utf-8", {
      link: '</llms.txt>; rel="describedby"; type="text/plain", </index.md>; rel="alternate"; type="text/markdown"',
    });
  },
});

function notFound(): Response {
  return new Response("not found", { status: 404, headers: { "content-type": "text/plain" } });
}

// A single-page-app shell with hostile crawler rules and stale discovery files.
const bad = Bun.serve({
  port: 0,
  fetch(request) {
    const { pathname } = new URL(request.url);
    if (pathname === "/robots.txt") {
      return text(
        [
          "User-agent: *",
          "Disallow: /private",
          "Content-Signal: ai-train=maybe",
          "",
          "User-agent: Googlebot",
          "User-agent: OAI-SearchBot",
          "Disallow: /",
          "",
          "Sitemap: /missing.xml",
          "Sitemap: /sitemap.xml",
        ].join("\n"),
      );
    }
    if (pathname === "/sitemap.xml") {
      return text(
        "<urlset><url><loc><![CDATA[/broken]]></loc></url><url><loc>mailto:nobody</loc></url></urlset>",
        "text/xml",
      );
    }
    if (pathname === "/skill.md") return text("changed after the index was written", "text/markdown");
    if (pathname === "/.well-known/agent-skills/index.json") {
      const stale = { name: "stale", type: "skill-md", description: "Stale.", url: "/skill.md", digest: sha256("old") };
      return Response.json({ skills: [stale, { name: "partial" }] });
    }
    if (pathname === "/.well-known/api-catalog") return Response.json({ linkset: [{ anchor: "/api" }] });
    if (pathname === "/broken") {
      return text(
        `<!doctype html><html><head><title>Broken</title>
        <link rel="canonical" href="/broken"><link rel="canonical" href="https://other.example/broken">
        <meta name="robots" content="noindex"><meta property="og:image" content="/og.png">
        <script type="application/ld+json">{ not json }</script></head>
        <body><h1>One</h1><h1>Two</h1><img src="/a.png"></body></html>`,
        "text/html",
      );
    }
    // A header rule labels the shell as Markdown for an agent. The body stays HTML.
    if (pathname === "/" && request.headers.get("accept") === "text/markdown") {
      return text("<!doctype html><html><head><title></title></head><body></body></html>", "text/markdown", {
        vary: "Accept",
      });
    }
    // Every other path returns the same empty shell with status 200.
    return text(
      '<!doctype html><html><head><title></title></head><body><div id="root"></div><script>var words = "a b c";</script></body></html>',
      "text/html",
      { link: '</style.css>; rel="preload"; as="style"' },
    );
  },
});

// A deployment whose firewall lets a client read the home page and robots.txt, and challenges every other path.
const challenged = Bun.serve({
  port: 0,
  fetch(request) {
    const { pathname } = new URL(request.url);
    if (pathname === "/robots.txt") return text("User-agent: *\nAllow: /\n\nSitemap: /sitemap.xml\n");
    if (pathname === "/") {
      return text(
        `<!doctype html><html lang="en"><head>${goodHead("")}</head><body>${goodBody}</body></html>`,
        "text/html",
      );
    }
    return new Response("<!doctype html><title>Security Checkpoint</title>", {
      status: 429,
      headers: { "content-type": "text/html", "x-vercel-mitigated": "challenge" },
    });
  },
});

afterAll(() => {
  good.stop(true);
  bad.stop(true);
  challenged.stop(true);
});

async function probe(...args: string[]): Promise<{ code: number; report: Report; stderr: string }> {
  const child = Bun.spawn(["bun", "run", "--no-install", script, ...args], { stdout: "pipe", stderr: "pipe" });
  const [stdout, stderr, code] = await Promise.all([
    new Response(child.stdout).text(),
    new Response(child.stderr).text(),
    child.exited,
  ]);
  return { code, report: stdout.trim().startsWith("{") ? JSON.parse(stdout) : ({} as Report), stderr };
}

const statuses = (checks: Check[]) => Object.fromEntries(checks.map((check) => [check.id, check.status]));
const detail = (checks: Check[], id: string) => checks.find((check) => check.id === id)?.detail;

test("a well-formed site passes site and page checks through a local origin", async () => {
  const { code, report } = await probe(good.url.href);
  expect(code).toBe(0);
  expect(statuses(report.site)).toEqual({
    "site.bot-challenge": "pass",
    "robots.present": "pass",
    "robots.crawlable": "pass",
    "robots.sitemap": "pass",
    "robots.ai-rules": "pass",
    "robots.ai-search-access": "pass",
    "robots.ai-training-policy": "info",
    "robots.content-signal": "pass",
    "sitemap.valid": "pass",
    "sitemap.origin": "pass",
    "sitemap.lastmod": "pass",
    "site.not-found": "pass",
    "pages.unique-titles": "pass",
    "pages.unique-descriptions": "pass",
    "pages.unique-canonicals": "pass",
    "agent.link-headers": "pass",
    "agent.markdown-negotiation": "pass",
    "agent.agent-skills": "pass",
    "agent.llms-txt": "pass",
    "agent.api-catalog": "pass",
    "agent.mcp-server-card": "info",
    "agent.a2a-agent-card": "info",
    "agent.ai-catalog": "info",
    "agent.oauth-protected-resource": "info",
    "agent.oauth-authorization-server": "info",
    "agent.openid-configuration": "info",
    "agent.web-bot-auth": "info",
  });
  // A named group replaces the wildcard group for that crawler only.
  const training = detail(report.site, "robots.ai-training-policy") ?? "";
  expect(training).toContain("GPTBot=disallow");
  expect(training).toContain("ClaudeBot=allow");
  expect(training).toContain("__usage_ai-training=disallow");
  expect(detail(report.site, "agent.link-headers")).toBe("rel describedby, alternate");
  // The sitemap and the skills index name the production origin. The probe fetches both from the local origin.
  expect(report.pages.map((entry) => new URL(entry.url).pathname).sort()).toEqual(["/", "/blog/post", "/docs/intro"]);
  expect(detail(report.site, "agent.agent-skills")).toBe("1 skill with a matching digest");
  for (const entry of report.pages) {
    expect(entry.checks.filter((check) => check.status === "fail" || check.status === "warn")).toEqual([]);
  }
  expect(detail(report.pages[0]?.checks ?? [], "page.json-ld")).toBe("Article, TechArticle, WebSite");
  expect(report.summary.fail).toBe(0);
});

test.each(["ai-catalog", "ard"])("AI Catalog Link header accepts rel %s", async (relation) => {
  const site = Bun.serve({
    port: 0,
    fetch(request) {
      if (new URL(request.url).pathname !== "/") return notFound();
      return text("<!doctype html><title>Fixture</title>", "text/html", {
        link: `</.well-known/ai-catalog.json>; rel="${relation}"`,
      });
    },
  });
  try {
    const { code, report } = await probe(site.url.href, "--sample", "0");
    expect(code).toBe(0);
    expect(statuses(report.site)["agent.link-headers"]).toBe("pass");
    expect(detail(report.site, "agent.link-headers")).toBe(`rel ${relation}`);
  } finally {
    site.stop(true);
  }
});

const catalogEntry = { identifier: "fixture", type: "application/json", url: "https://fixture.example/artifact" };

test.each([
  { name: "empty catalog", catalog: { specVersion: "0.9", entries: [] }, expected: "pass", scannerWarn: true },
  { name: "missing version", catalog: { entries: [catalogEntry] }, expected: "fail" },
  { name: "numeric version", catalog: { specVersion: 0.9, entries: [] }, expected: "fail" },
  { name: "patch version", catalog: { specVersion: "0.9.1", entries: [] }, expected: "fail" },
  { name: "missing entries", catalog: { specVersion: "0.9" }, expected: "fail" },
  { name: "non-array entries", catalog: { specVersion: "0.9", entries: {} }, expected: "fail" },
  { name: "minimal catalog", catalog: { specVersion: "0.9", entries: [catalogEntry] }, expected: "pass" },
  {
    name: "inline artifact",
    catalog: { specVersion: "0.9", entries: [{ identifier: "inline", type: "custom", data: false }] },
    expected: "pass",
  },
  { name: "null entry", catalog: { specVersion: "0.9", entries: [null] }, expected: "fail" },
  {
    name: "empty identifier",
    catalog: { specVersion: "0.9", entries: [{ ...catalogEntry, identifier: "" }] },
    expected: "fail",
  },
  {
    name: "non-string type",
    catalog: { specVersion: "0.9", entries: [{ ...catalogEntry, type: 42 }] },
    expected: "fail",
  },
  {
    name: "both content fields",
    catalog: { specVersion: "0.9", entries: [{ ...catalogEntry, data: null }] },
    expected: "fail",
  },
  {
    name: "no content field",
    catalog: { specVersion: "0.9", entries: [{ identifier: "fixture", type: "custom" }] },
    expected: "fail",
  },
  {
    name: "non-string URL",
    catalog: { specVersion: "0.9", entries: [{ ...catalogEntry, url: 42 }] },
    expected: "fail",
  },
])("AI Catalog reports $name", async ({ catalog, expected, scannerWarn }) => {
  let catalogRequests = 0;
  const site = Bun.serve({
    port: 0,
    fetch(request) {
      const { pathname } = new URL(request.url);
      if (pathname === "/.well-known/ai-catalog.json") {
        catalogRequests++;
        return Response.json(catalog);
      }
      if (pathname === "/") return text("<!doctype html><title>Fixture</title>", "text/html");
      return notFound();
    },
  });
  try {
    const { code, report } = await probe(site.url.href, "--sample", "0");
    expect(code).toBe(0);
    expect(catalogRequests).toBe(1);
    expect(statuses(report.site)["agent.ai-catalog"]).toBe(expected);
    expect(statuses(report.site)["agent.ai-catalog-scanner"]).toBe(scannerWarn ? "warn" : undefined);
    if (scannerWarn) expect(detail(report.site, "agent.ai-catalog-scanner")).toContain("isitagentready.com");
  } finally {
    site.stop(true);
  }
});

test("the public probe keeps sitemap paths and redirects on the target origin and bounds failed requests", async () => {
  let outsideRequests = 0;
  const outside = Bun.serve({
    hostname: "127.0.0.1",
    port: 0,
    fetch() {
      outsideRequests++;
      return notFound();
    },
  });
  let sitemapRequests = 0;
  const site = Bun.serve({
    hostname: "127.0.0.1",
    port: 0,
    fetch(request) {
      const { pathname, origin } = new URL(request.url);
      if (pathname === "/robots.txt") {
        return text(Array.from({ length: 8 }, (_, i) => `Sitemap: /map${i}.xml`).join("\n"));
      }
      if (pathname.startsWith("/map")) {
        sitemapRequests++;
        if (pathname !== "/map0.xml") return notFound();
        return text(`<urlset><url><loc>${origin}//${outside.url.host}/docs</loc></url></urlset>`, "application/xml");
      }
      if (pathname === "/start") return new Response(null, { status: 301, headers: { location: "/docs" } });
      if (pathname === "/leave") return Response.redirect(outside.url.href);
      return text("<!doctype html><title>Page</title>", "text/html");
    },
  });
  try {
    const { code, report } = await probe(site.url.href, "--page", "/start?q=1", "--page", "/leave", "--sample", "10");
    expect(code).toBe(0);
    expect(outsideRequests).toBe(0);
    expect(sitemapRequests).toBe(5);
    expect(report.pages.map((page) => page.url)).toEqual([
      site.url.href,
      site.url.href + "start?q=1",
      site.url.href + "leave",
      site.url.href + "/" + outside.url.host + "/docs",
    ]);
    expect(statuses(report.pages[1]?.checks ?? [])["page.status"]).toBe("pass");
    expect(detail(report.site, "site.cross-origin-redirect")).toContain("/leave");
    expect(detail(report.site, "sitemap.valid")).toContain("limit");
  } finally {
    site.stop(true);
    outside.stop(true);
  }
});

test("Markdown negotiation requires an exact Accept field in Vary", async () => {
  const { report } = await probe(good.url.href, "--page", "/encoding-only", "--sample", "0");
  expect(statuses(report.site)["agent.markdown-negotiation"]).toBe("warn");
  expect(detail(report.site, "agent.markdown-negotiation")).toContain("1 without Vary: Accept");
});

test("hostile robots rules, an app-shell fallback, and stale discovery files produce findings", async () => {
  const { code, report } = await probe(bad.url.href, "--page", "/broken", "--page", "/broken?again", "--sample", "0");
  expect(code).toBe(0);
  expect(statuses(report.site)).toMatchObject({
    "robots.present": "pass",
    "robots.crawlable": "fail",
    "robots.ai-search-access": "warn",
    "robots.content-signal": "fail",
    "sitemap.valid": "warn",
    "sitemap.origin": "fail",
    "sitemap.lastmod": "warn",
    "site.not-found": "fail",
    "pages.unique-titles": "warn",
    "pages.unique-canonicals": "warn",
    "agent.link-headers": "warn",
    "agent.markdown-negotiation": "warn",
    "agent.agent-skills": "fail",
    "agent.api-catalog": "fail",
    "agent.llms-txt": "info",
  });
  // Only the crawler that a group names loses access. The others fall back to the wildcard group.
  expect(detail(report.site, "robots.ai-search-access")).toBe("AI search or user fetchers disallowed: OAI-SearchBot");
  expect(detail(report.site, "agent.agent-skills")).toBe(
    "stale: digest does not match the served artifact; partial: missing type, description, url, digest",
  );
  expect(detail(report.site, "agent.api-catalog")).toContain("expected application/linkset+json");
  expect(detail(report.site, "agent.markdown-negotiation")).toBe(
    "Accept: text/markdown returned Markdown for 0/3 probed pages, 1 with an HTML body labelled text/markdown",
  );
  // A relative entry and a non-http entry are both invalid, and the missing sitemap file is reported.
  expect(detail(report.site, "sitemap.valid")).toContain("/missing.xml: status 200, type text/html");
  expect(detail(report.site, "sitemap.origin")).toBe("entries are relative, invalid, or mixed: 2 relative or invalid");
  const [home, broken] = report.pages;
  expect(statuses(home?.checks ?? [])).toMatchObject({
    "page.title": "fail",
    "page.raw-text": "warn",
    "page.json-ld": "warn",
  });
  expect(statuses(broken?.checks ?? [])).toMatchObject({
    "page.canonical": "fail",
    "page.indexable": "fail",
    "page.lang": "warn",
    "page.h1": "warn",
    "page.open-graph": "fail",
    "page.json-ld": "fail",
    "page.image-alt": "warn",
  });
});

test("a bot challenge is reported, and the checks that read it are not judged as site state", async () => {
  const { code, report } = await probe(challenged.url.href, "--page", "/docs/intro");
  expect(code).toBe(0);
  expect(report.site[0]?.id).toBe("site.bot-challenge");
  expect(statuses(report.site)).toMatchObject({
    "site.bot-challenge": "warn",
    "robots.present": "pass",
    "sitemap.valid": "fail",
    "site.not-found": "warn",
    "agent.llms-txt": "info",
    "agent.agent-skills": "info",
  });
  const challenge = detail(report.site, "site.bot-challenge") ?? "";
  expect(challenge).toContain("/sitemap.xml");
  expect(challenge).toContain("/docs/intro");
  expect(challenge).not.toContain("/robots.txt");
  // A challenge status is not evidence that the site returns an error for a missing page.
  expect(detail(report.site, "site.not-found")).toContain("unverified");
  expect(detail(report.site, "sitemap.valid")).toBe("/sitemap.xml: status 429, type text/html, bot challenge");
  expect(detail(report.site, "agent.llms-txt")).toBe("/llms.txt unverified (bot challenge)");
  const page = report.pages.find((entry) => new URL(entry.url).pathname === "/docs/intro");
  expect(detail(page?.checks ?? [], "page.status")).toBe("status 429, type text/html, bot challenge");
});

test("the probe and browser sample text sitemaps without treating them as undated XML", async () => {
  let route = "/catalog.txt";
  let body = "https://fixture.example/first\r\nhttps://fixture.example/colțare?q=2\r\n";
  const server = Bun.serve({
    port: 0,
    fetch(request) {
      const { pathname } = new URL(request.url);
      if (pathname === "/robots.txt") return text(`User-agent: *\nSitemap: ${route}\n`);
      if (pathname === route) return text(body);
      return text("<title>Fixture</title>", "text/html");
    },
  });
  try {
    const { report } = await probe(server.url.href);
    expect(statuses(report.site)).toMatchObject({ "sitemap.valid": "pass", "sitemap.origin": "pass" });
    expect(statuses(report.site)["sitemap.lastmod"]).toBeUndefined();
    const paths = ["/", "/first", "/col%C8%9Bare?q=2"];
    expect(report.pages.map(({ url }) => url)).toEqual(paths.map((path) => server.url.origin + path));

    route = "/catalog";
    body += "/relative\nnot a URL\n";
    const mixed = await probe(server.url.href);
    expect(statuses(mixed.report.site)["sitemap.valid"]).toBe("warn");
    expect(detail(mixed.report.site, "sitemap.valid")).toContain(".txt");
    expect(detail(mixed.report.site, "sitemap.valid")).toContain("2 invalid");
    expect(mixed.report.pages).toHaveLength(3);
    const run = new Function("fetch", "location", `return (${snippet})();`);
    const result = await run(fetch, server.url);
    expect(result.markdown.map((row: { path: string }) => row.path)).toEqual(paths);
  } finally {
    server.stop(true);
  }
});

test("the browser snippet reads the challenged paths through the page's own fetch", async () => {
  // In a browser that passed the challenge, the same deployment answers every unknown path with the home document.
  const shell = "<!doctype html><html><head><title>Shell</title></head><body></body></html>";
  const requests: { path: string; origin: string; mode?: string; accept?: string }[] = [];
  const pageFetch = async (url: string, init: { headers?: Record<string, string>; mode?: string } = {}) => {
    const { origin, pathname: input } = new URL(url, "https://fixture.example");
    requests.push({ path: input, origin, mode: init.mode, accept: init.headers?.accept });
    if (input === "/robots.txt") {
      const extra = Array.from({ length: 8 }, (_, i) => `Sitemap: /extra-${i}.xml`);
      return text(["User-agent: *", "Allow: /", "Sitemap: https://fixture.example/map.xml", ...extra].join("\n"));
    }
    if (input === "/map.xml") {
      return text(
        "<urlset><url><loc>https://fixture.example//other.example/docs</loc></url><url><loc>https://fixture.example/docs</loc></url></urlset>",
        "application/xml",
      );
    }
    if (input === "/llms.txt") return text("# Fixture\n");
    if (input === "/docs" && init.headers?.accept === "text/markdown") {
      return text("# Docs\n", "text/markdown; charset=utf-8", { vary: "Accept" });
    }
    if (input === "/docs") return text(shell.replace("Shell", "Docs"), "text/html; charset=utf-8");
    return text(shell, "text/html; charset=utf-8", { link: '</llms.txt>; rel="describedby"' });
  };
  const run = new Function("fetch", "location", `return (${snippet})();`);
  const result = await run(pageFetch, { origin: "https://fixture.example" });
  const row = (wanted: string) => result.responses.find((entry: { path: string }) => entry.path === wanted);

  expect(result.origin).toBe("https://fixture.example");
  expect(requests.every(({ origin, mode }) => origin === result.origin && mode === "same-origin")).toBe(true);
  expect(row("/")).toMatchObject({
    status: 200,
    type: "text/html",
    title: "Shell",
    link: '</llms.txt>; rel="describedby"',
  });
  expect(row("/").sameAsHome).toBeUndefined();
  expect(row("/robots.txt").start).toContain("Sitemap: https://fixture.example/map.xml");
  // The sitemap that robots.txt declares is read from the audited origin, and its pages are sampled.
  expect(row("/map.xml")).toMatchObject({ status: 200, type: "application/xml" });
  expect(requests.filter(({ path }) => path.endsWith(".xml"))).toHaveLength(5);
  expect(row("//other.example/docs")).toMatchObject({ status: 200 });
  expect(row("/docs")).toMatchObject({ status: 200, title: "Docs" });
  expect(row("/docs").sameAsHome).toBeUndefined();
  // An app-shell fallback returns the home document for a missing file and for an unknown path.
  expect(row("/sitemap.xml")).toMatchObject({ status: 200, type: "text/html", sameAsHome: true });
  expect(row(result.missingPath)).toMatchObject({ status: 200, sameAsHome: true });
  expect(row("/llms.txt")).toMatchObject({ type: "text/plain", start: "# Fixture\n" });
  expect(result.markdown).toEqual([
    { path: "/", status: 200, type: "text/html", vary: undefined, error: undefined, htmlBody: true },
    { path: "//other.example/docs", status: 200, type: "text/html", vary: undefined, error: undefined, htmlBody: true },
    { path: "/docs", status: 200, type: "text/markdown", vary: "Accept", error: undefined, htmlBody: undefined },
  ]);
  expect(requests.filter((request) => request.accept === "text/markdown").map((request) => request.path)).toEqual([
    "/",
    "//other.example/docs",
    "/docs",
  ]);
});

test("usage errors exit 2 and an unreachable origin exits 1", async () => {
  expect((await probe()).code).toBe(2);
  expect((await probe(good.url.href, "--sample", "many")).code).toBe(2);
  const unreachable = await probe("http://127.0.0.1:1", "--timeout", "500");
  expect(unreachable.code).toBe(1);
  expect(unreachable.stderr).toContain("unreachable");
});
