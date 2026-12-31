#!/usr/bin/env bun
/**
 * Probe a website for search-engine and AI-agent readiness signals.
 * Prints one JSON report on stdout. Findings do not change the exit code.
 */

const USAGE = `Usage: bun run probe-site.ts <url> [options]

Probe a site origin and a sample of its pages. Print one JSON report on stdout.
URLs from the sitemap are fetched from the probed origin, so a local build works.

Options:
  --page <path-or-url>  Probe this page too. Repeat for several pages.
  --sample <n>          Pages to sample from the sitemap (default 5, max 50).
  --timeout <ms>        Per-request timeout (default 10000).
  -h, --help            Show this help.

Statuses: pass, warn, fail, info (optional or policy signal; judge by site type).
Exit codes: 0 report printed, 1 site unreachable, 2 usage error.`;

const MAX_BYTES = 2 * 1024 * 1024;
const MAX_SITEMAP_FILES = 5;
const MAX_REDIRECTS = 20;
const REDIRECT_STATUSES = new Set([301, 302, 303, 307, 308]);
const MAX_SKILLS = 20;
const POOL = 4;
const USER_AGENT = "site-probe/1.0 (website audit helper)";

/** Crawler tokens by purpose. Search and user tokens control visibility in AI answers. Training tokens are policy. */
const AI_AGENTS: Record<string, "search" | "user" | "training"> = {
  "OAI-SearchBot": "search",
  "Claude-SearchBot": "search",
  PerplexityBot: "search",
  "MistralAI-Index": "search",
  "Amzn-SearchBot": "search",
  "meta-webindexer": "search",
  DuckAssistBot: "search",
  "ChatGPT-User": "user",
  "Claude-User": "user",
  "Perplexity-User": "user",
  "MistralAI-User": "user",
  GPTBot: "training",
  ClaudeBot: "training",
  "Google-Extended": "training",
  "Applebot-Extended": "training",
  "meta-externalagent": "training",
  "MistralAI-Training": "training",
  Amazonbot: "training",
  Bytespider: "training",
  CCBot: "training",
};

/** Link relations that point an agent at machine-readable resources (RFC 8288, RFC 9727). */
const AGENT_RELS = ["api-catalog", "service-desc", "service-doc", "describedby", "ai-catalog", "ard"];

/** Response headers that mark a challenge page. A firewall serves that page in place of the site. */
const CHALLENGE_HEADERS = ["cf-mitigated", "x-vercel-mitigated"];

type Status = "pass" | "warn" | "fail" | "info";
type Check = { id: string; status: Status; detail: string };
type Fetched = {
  pathname: string;
  status: number;
  type: string;
  headers: Headers;
  bytes: Uint8Array;
  body: string;
  truncated: boolean;
  challenged: boolean;
};
/** A string describes a failure. A passing file can also supply a separate advisory check. */
type Validation = string | null | Check;
type Validator = (file: Fetched) => Validation;
type Options = { target: string; pages: string[]; sample: number; timeout: number };
type Rule = { allow: boolean; path: string };
type Group = { agents: string[]; rules: Rule[] };
type Robots = { groups: Group[]; sitemaps: string[]; signals: string[] };
type Sitemap = { entries: { loc: string; lastmod?: boolean }[]; files: number; problems: string[]; partial: boolean };
type PageFacts = {
  lang: string | null;
  titles: string[];
  meta: Map<string, string[]>;
  links: { rel: string; href: string; type: string; hreflang: string }[];
  h1: number;
  images: number;
  imagesWithoutAlt: number;
  jsonLd: string[];
  words: number;
};
type PageReport = { url: string; title: string; description: string; canonical: string; checks: Check[] };

const check = (id: string, status: Status, detail: string): Check => ({ id, status, detail });
const plural = (count: number, word: string) => `${count} ${word}${count === 1 ? "" : "s"}`;
const isLoopback = (host: string) => /^(localhost$|127\.|\[::1\]$|0\.0\.0\.0$)/.test(host);
const isHtml = (file: Fetched) => file.type === "text/html" || /^\s*<(!doctype|html)\b/i.test(file.body);
const describeResponse = (file: Fetched | null) =>
  file
    ? `status ${file.status}, type ${file.type || "unknown"}${file.challenged ? ", bot challenge" : ""}`
    : "request failed";

function usage(message: string): never {
  console.error(`error: ${message}\n\n${USAGE}`);
  process.exit(2);
}

function parseArgs(argv: string[]): Options {
  const parsed: Options = { target: "", pages: [], sample: 5, timeout: 10_000 };
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i] ?? "";
    if (arg === "-h" || arg === "--help") {
      console.log(USAGE);
      process.exit(0);
    }
    if (arg === "--page" || arg === "--sample" || arg === "--timeout") {
      const value = argv[++i];
      if (value === undefined) usage(`${arg} requires a value`);
      if (arg === "--page") parsed.pages.push(value);
      else {
        const number = Number(value);
        if (!Number.isInteger(number) || number < 0) usage(`${arg} requires a non-negative integer`);
        if (arg === "--sample") parsed.sample = Math.min(number, 50);
        else parsed.timeout = Math.max(number, 1);
      }
    } else if (arg.startsWith("-")) usage(`unknown option ${arg}`);
    else if (parsed.target) usage("expected exactly one URL");
    else parsed.target = arg;
  }
  if (!parsed.target) usage("missing URL");
  return parsed;
}

const options = parseArgs(process.argv.slice(2));
let base: URL;
try {
  base = new URL(/^https?:\/\//i.test(options.target) ? options.target : `https://${options.target}`);
} catch {
  usage(`invalid URL ${options.target}`);
}

async function readBounded(response: Response): Promise<{ bytes: Uint8Array; truncated: boolean }> {
  const reader = response.body?.getReader();
  if (!reader) return { bytes: new Uint8Array(), truncated: false };
  const chunks: Uint8Array[] = [];
  let size = 0;
  while (size <= MAX_BYTES) {
    const { done, value } = await reader.read();
    if (done) return { bytes: Buffer.concat(chunks), truncated: false };
    chunks.push(value);
    size += value.byteLength;
  }
  await reader.cancel().catch(() => {});
  return { bytes: Buffer.concat(chunks).subarray(0, MAX_BYTES), truncated: true };
}

/** Paths that a firewall answered with a challenge page. Their responses describe the firewall, not the site. */
const challengedPaths = new Set<string>();
const crossOriginRedirects = new Set<string>();

async function get(url: string | URL, accept = "text/html,application/xhtml+xml,*/*;q=0.8"): Promise<Fetched | null> {
  try {
    const init: RequestInit = {
      headers: { "user-agent": USER_AGENT, accept },
      redirect: "manual",
      signal: AbortSignal.timeout(options.timeout),
    };
    let response = await fetch(url, init);
    for (let count = 0; REDIRECT_STATUSES.has(response.status); count++) {
      const location = response.headers.get("location");
      if (!location) break;
      const next = new URL(location, response.url);
      if (next.origin !== base.origin) {
        crossOriginRedirects.add(new URL(url).pathname);
        break;
      }
      await response.body?.cancel();
      if (count === MAX_REDIRECTS) return null;
      response = await fetch(next, init);
    }
    const type = (response.headers.get("content-type") ?? "").split(";")[0] ?? "";
    const { bytes, truncated } = await readBounded(response);
    const challenged = CHALLENGE_HEADERS.some((name) => response.headers.get(name)?.toLowerCase() === "challenge");
    if (challenged) challengedPaths.add(new URL(url).pathname);
    return {
      pathname: new URL(response.url).pathname,
      status: response.status,
      type: type.trim().toLowerCase(),
      headers: response.headers,
      bytes,
      body: new TextDecoder().decode(bytes),
      truncated,
      challenged,
    };
  } catch {
    return null;
  }
}

/** Resolve a path or URL against the probed origin, so that production URLs work against a local build. */
function onBase(value: string): URL | null {
  try {
    const url = new URL(value, base);
    if (url.protocol !== "http:" && url.protocol !== "https:") return null;
    // Keep a leading double slash in the path instead of parsing it as a new host.
    return new URL(base.origin + url.pathname + url.search);
  } catch {
    return null;
  }
}

async function mapPool<T, R>(items: T[], worker: (item: T) => Promise<R>): Promise<R[]> {
  const results: R[] = [];
  let next = 0;
  const run = async () => {
    while (next < items.length) {
      const index = next++;
      results[index] = await worker(items[index] as T);
    }
  };
  await Promise.all(Array.from({ length: Math.min(POOL, items.length) }, run));
  return results;
}

// ---------------------------------------------------------------------------
// robots.txt
// ---------------------------------------------------------------------------

function parseRobots(text: string): Robots {
  const robots: Robots = { groups: [], sitemaps: [], signals: [] };
  let group: Group | null = null;
  let inAgentRun = false;
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.replace(/#.*$/, "").trim();
    const colon = line.indexOf(":");
    if (colon < 1) continue;
    const key = line.slice(0, colon).trim().toLowerCase();
    const value = line.slice(colon + 1).trim();
    if (key === "user-agent") {
      if (!group || !inAgentRun) {
        group = { agents: [], rules: [] };
        robots.groups.push(group);
      }
      group.agents.push(value.toLowerCase());
      inAgentRun = true;
    } else if (key === "sitemap") robots.sitemaps.push(value);
    else if (key === "allow" || key === "disallow") {
      inAgentRun = false;
      group?.rules.push({ allow: key === "allow", path: value });
    } else if (key === "content-signal") {
      inAgentRun = false;
      robots.signals.push(value);
    }
  }
  return robots;
}

function ruleMatches(pattern: string, path: string): boolean {
  const anchored = pattern.endsWith("$");
  const source = (anchored ? pattern.slice(0, -1) : pattern)
    .split("*")
    .map((part) => part.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"))
    .join(".*");
  return new RegExp(`^${source}${anchored ? "$" : ""}`).test(path);
}

/** RFC 9309: a group that names the crawler replaces the wildcard group. The longest match wins. Allow wins a tie. */
function access(robots: Robots, token: string, path = "/"): { allowed: boolean; named: boolean } {
  const name = token.toLowerCase();
  let groups = robots.groups.filter((group) => group.agents.includes(name));
  const named = groups.length > 0;
  if (!named) groups = robots.groups.filter((group) => group.agents.includes("*"));
  let best: Rule | null = null;
  for (const rule of groups.flatMap((group) => group.rules)) {
    if (rule.path === "" || !ruleMatches(rule.path, path)) continue;
    if (!best || rule.path.length > best.path.length || (rule.path.length === best.path.length && rule.allow)) {
      best = rule;
    }
  }
  return { allowed: best?.allow ?? true, named };
}

function robotsChecks(file: Fetched | null): { checks: Check[]; robots: Robots | null } {
  if (!file || file.status !== 200 || isHtml(file)) {
    // RFC 9309: crawlers read a 4xx as "no restrictions" and a 5xx as "disallow everything".
    const status: Status = file && file.status >= 400 && file.status < 500 ? "warn" : "fail";
    return {
      checks: [check("robots.present", status, `/robots.txt is not served (${describeResponse(file)})`)],
      robots: null,
    };
  }
  const robots = parseRobots(file.body);
  const checks = [
    robots.groups.length > 0 && file.type === "text/plain"
      ? check("robots.present", "pass", plural(robots.groups.length, "User-agent group"))
      : check(
          "robots.present",
          "warn",
          `${plural(robots.groups.length, "User-agent group")}, type ${file.type || "unknown"}`,
        ),
    access(robots, "Googlebot").allowed && access(robots, "Bingbot").allowed
      ? check("robots.crawlable", "pass", "search crawlers may fetch /")
      : check("robots.crawlable", "fail", "robots.txt disallows / for Googlebot or Bingbot"),
    robots.sitemaps.length > 0
      ? check("robots.sitemap", "pass", robots.sitemaps.join(", "))
      : check("robots.sitemap", "warn", "no Sitemap directive"),
  ];

  const named: string[] = [];
  const blocked: string[] = [];
  const training: string[] = [];
  for (const [token, purpose] of Object.entries(AI_AGENTS)) {
    const result = access(robots, token);
    if (result.named) named.push(token);
    if (purpose === "training") training.push(`${token}=${result.allowed ? "allow" : "disallow"}`);
    else if (!result.allowed) blocked.push(token);
  }
  // A pseudo-agent from an IETF draft that some vendors honor. It states a preference only when a group names it.
  const usagePolicy = access(robots, "__usage_ai-training");
  if (usagePolicy.named) training.push(`__usage_ai-training=${usagePolicy.allowed ? "allow" : "disallow"}`);
  const wildcard = robots.groups.some((group) => group.agents.includes("*") && group.rules.length > 0);
  if (named.length > 0) checks.push(check("robots.ai-rules", "pass", `groups name ${named.join(", ")}`));
  else if (wildcard) checks.push(check("robots.ai-rules", "pass", "the wildcard group applies to AI crawlers"));
  else checks.push(check("robots.ai-rules", "warn", "no rule applies to AI crawlers"));
  checks.push(
    blocked.length > 0
      ? check("robots.ai-search-access", "warn", `AI search or user fetchers disallowed: ${blocked.join(", ")}`)
      : check("robots.ai-search-access", "pass", "AI search and user fetchers may fetch /"),
    check("robots.ai-training-policy", "info", training.join(", ")),
  );

  const signals = robots.signals.join(", ");
  const pairs = signals.match(/\b(search|ai-input|ai-train)\s*=\s*(yes|no)\b/gi) ?? [];
  if (robots.signals.length === 0) checks.push(check("robots.content-signal", "warn", "no Content-Signal directive"));
  else if (pairs.length === 0) checks.push(check("robots.content-signal", "fail", `no valid signal in "${signals}"`));
  else checks.push(check("robots.content-signal", "pass", pairs.join(", ")));
  return { checks, robots };
}

// ---------------------------------------------------------------------------
// Sitemap
// ---------------------------------------------------------------------------

/** An absolute http or https URL, or null. `URL.canParse` alone accepts every `scheme:` string. */
function httpUrl(value: string): URL | null {
  return /^https?:\/\//i.test(value) && URL.canParse(value) ? new URL(value) : null;
}

/** The `<loc>` values in a sitemap fragment. The pattern cannot cross a tag, so the scan stays linear. */
function locations(xml: string): string[] {
  const pattern = /<loc>\s*(?:<!\[CDATA\[)?\s*([^<\s]+?)\s*(?:\]\]>)?\s*<\/loc>/gi;
  return [...xml.matchAll(pattern)].map((match) => (match[1] ?? "").replace(/&amp;/g, "&"));
}

async function loadSitemap(declared: string[]): Promise<Sitemap> {
  const queue = declared.length > 0 ? [...declared] : ["/sitemap.xml"];
  const sitemap: Sitemap = { entries: [], files: 0, problems: [], partial: false };
  for (let attempts = 0; queue.length > 0 && attempts < MAX_SITEMAP_FILES; attempts++) {
    const location = queue.shift() ?? "";
    const url = onBase(location);
    const file = url ? await get(url, "application/xml,text/xml,text/plain,*/*;q=0.8") : null;
    if (!file || file.status !== 200 || file.challenged || isHtml(file)) {
      sitemap.problems.push(`${location}: ${describeResponse(file)}`);
      continue;
    }
    sitemap.files++;
    sitemap.partial ||= file.truncated;
    if (/<sitemapindex\b/i.test(file.body)) {
      for (const child of locations(file.body)) queue.push(child);
    } else if (/<urlset\b/i.test(file.body)) {
      for (const block of file.body.split(/<\/url>/i)) {
        const loc = locations(block)[0];
        if (loc !== undefined) sitemap.entries.push({ loc, lastmod: /<lastmod>/i.test(block) });
      }
    } else if (file.type === "text/plain") {
      const lines = file.body.split("\n");
      if (file.truncated) lines.pop();
      let invalid = 0;
      for (const line of lines) {
        const loc = line.trim();
        if (!loc) continue;
        if (/\s/.test(loc) || !httpUrl(loc)) invalid++;
        else sitemap.entries.push({ loc });
      }
      if (invalid) sitemap.problems.push(`${location}: ${plural(invalid, "invalid text sitemap line")}`);
      else if (!file.body.trim()) sitemap.problems.push(`${location}: empty text sitemap`);
      if (!file.pathname.endsWith(".txt")) sitemap.problems.push(`${location}: text sitemap URL should end in .txt`);
    } else sitemap.problems.push(`${location}: no <urlset> or <sitemapindex> element`);
  }
  if (queue.length) sitemap.problems.push(`stopped at the ${MAX_SITEMAP_FILES}-file sitemap limit`);
  return sitemap;
}

/** The single origin that every sitemap entry uses, or null when an entry is relative or invalid, or origins differ. */
function sitemapOrigin(sitemap: Sitemap): { origin: URL | null; list: string } {
  const origins = new Set<string>();
  let invalid = 0;
  for (const entry of sitemap.entries) {
    const url = httpUrl(entry.loc);
    if (url) origins.add(url.origin);
    else invalid++;
  }
  const [only] = origins;
  const list = [...origins, ...(invalid > 0 ? [`${invalid} relative or invalid`] : [])].join(", ");
  return { origin: invalid === 0 && origins.size === 1 && only ? new URL(only) : null, list };
}

function sitemapChecks(sitemap: Sitemap): Check[] {
  const { entries, files, problems } = sitemap;
  if (entries.length === 0) return [check("sitemap.valid", "fail", problems.join("; ") || "no URL entries found")];
  const size = `${plural(entries.length, "URL")} in ${plural(files, "file")}${sitemap.partial ? ", a large file read in part" : ""}`;
  const summary = [size, ...problems].join("; ");
  const checks = [check("sitemap.valid", problems.length > 0 ? "warn" : "pass", summary)];
  const { origin, list } = sitemapOrigin(sitemap);
  if (!origin) checks.push(check("sitemap.origin", "fail", `entries are relative, invalid, or mixed: ${list}`));
  else if (isLoopback(origin.hostname)) checks.push(check("sitemap.origin", "fail", `entries use ${list}`));
  else if (origin.origin !== base.origin && !isLoopback(base.hostname)) {
    checks.push(check("sitemap.origin", "warn", `entries use ${list}, not the probed origin ${base.origin}`));
  } else checks.push(check("sitemap.origin", "pass", list));
  const xml = entries.filter((entry) => entry.lastmod !== undefined);
  if (xml.length) {
    const dated = xml.filter((entry) => entry.lastmod).length;
    checks.push(
      check("sitemap.lastmod", dated === xml.length ? "pass" : "warn", `${dated}/${xml.length} have <lastmod>`),
    );
  }
  return checks;
}

/** Pick pages round-robin across top-level path sections, so that the sample covers different templates. */
function samplePages(sitemap: Sitemap, count: number): string[] {
  const sections = new Map<string, string[]>();
  for (const entry of sitemap.entries) {
    const url = onBase(entry.loc);
    if (!url || url.pathname === "/") continue;
    const section = url.pathname.split("/")[1] ?? "";
    const urls = sections.get(section);
    if (urls) urls.push(url.href);
    else sections.set(section, [url.href]);
  }
  const picked: string[] = [];
  for (let round = 0; picked.length < count; round++) {
    const before = picked.length;
    for (const urls of sections.values()) {
      const url = urls[round];
      if (url !== undefined && picked.length < count) picked.push(url);
    }
    if (picked.length === before) break;
  }
  return picked;
}

// ---------------------------------------------------------------------------
// Pages
// ---------------------------------------------------------------------------

async function extractFacts(html: string): Promise<PageFacts> {
  const facts: PageFacts = {
    lang: null,
    titles: [],
    meta: new Map(),
    links: [],
    h1: 0,
    images: 0,
    imagesWithoutAlt: 0,
    jsonLd: [],
    words: 0,
  };
  let title = "";
  let block = "";
  let hidden = 0;
  await new HTMLRewriter()
    .on("html", { element: (el) => void (facts.lang = el.getAttribute("lang")) })
    .on("head title", {
      text(chunk) {
        title += chunk.text;
        if (chunk.lastInTextNode) {
          facts.titles.push(title.trim());
          title = "";
        }
      },
    })
    .on("meta", {
      element(el) {
        const key = (el.getAttribute("name") ?? el.getAttribute("property") ?? "").toLowerCase();
        if (key) facts.meta.set(key, [...(facts.meta.get(key) ?? []), el.getAttribute("content") ?? ""]);
      },
    })
    .on("link[rel]", {
      element(el) {
        facts.links.push({
          rel: (el.getAttribute("rel") ?? "").toLowerCase(),
          href: el.getAttribute("href") ?? "",
          type: (el.getAttribute("type") ?? "").toLowerCase(),
          hreflang: el.getAttribute("hreflang") ?? "",
        });
      },
    })
    .on("h1", { element: () => void facts.h1++ })
    .on("img", {
      element(el) {
        facts.images++;
        if (!el.hasAttribute("alt")) facts.imagesWithoutAlt++;
      },
    })
    .on('script[type="application/ld+json"]', {
      text(chunk) {
        block += chunk.text;
        if (chunk.lastInTextNode) {
          facts.jsonLd.push(block);
          block = "";
        }
      },
    })
    .on("script, style, template, noscript, svg", {
      element(el) {
        hidden++;
        el.onEndTag(() => void hidden--);
      },
    })
    .on("body", {
      text(chunk) {
        if (hidden === 0) facts.words += chunk.text.split(/\s+/).filter((word) => /\p{L}/u.test(word)).length;
      },
    })
    .transform(new Response(html))
    .text();
  return facts;
}

function schemaTypes(node: unknown, found: Set<string>): void {
  if (Array.isArray(node)) for (const item of node) schemaTypes(item, found);
  else if (node && typeof node === "object") {
    const record = node as Record<string, unknown>;
    for (const type of [record["@type"]].flat()) if (typeof type === "string") found.add(type);
    schemaTypes(record["@graph"], found);
  }
}

async function pageChecks(url: string, inSitemap: boolean): Promise<PageReport> {
  const page = await get(url);
  if (!page || page.status !== 200 || !isHtml(page)) {
    const checks = [check("page.status", "fail", describeResponse(page))];
    return { url, title: "", description: "", canonical: "", checks };
  }
  const facts = await extractFacts(page.body);
  const first = (key: string) => facts.meta.get(key)?.[0]?.trim() ?? "";
  const checks = [check("page.status", "pass", "200")];
  const add = (id: string, status: Status, detail: string) => checks.push(check(`page.${id}`, status, detail));

  const title = facts.titles[0] ?? "";
  if (!title) add("title", "fail", "missing or empty <title>");
  else if (facts.titles.length > 1) add("title", "warn", `${facts.titles.length} <title> elements in <head>`);
  else add("title", "pass", `${title.length} characters`);

  const description = first("description");
  if (description) add("description", "pass", `${description.length} characters`);
  else add("description", "warn", "missing meta description");

  const canonicals = facts.links.filter((link) => link.rel === "canonical").map((link) => link.href);
  const canonical = canonicals[0] ?? "";
  if (canonicals.length === 0) add("canonical", "warn", "missing rel=canonical");
  else if (new Set(canonicals).size > 1) add("canonical", "fail", `conflicting values: ${canonicals.join(", ")}`);
  else if (!/^https?:\/\//i.test(canonical) || !URL.canParse(canonical)) {
    add("canonical", "fail", `not an absolute URL: ${canonical}`);
  } else if (isLoopback(new URL(canonical).hostname)) add("canonical", "fail", `loopback origin: ${canonical}`);
  else add("canonical", "pass", canonical);

  const directives = [...(facts.meta.get("robots") ?? []), page.headers.get("x-robots-tag") ?? ""]
    .filter(Boolean)
    .join(", ")
    .toLowerCase();
  if (!/\b(noindex|none)\b/.test(directives)) add("indexable", "pass", directives || "no robots restrictions");
  else if (inSitemap) add("indexable", "fail", `"${directives}" on a page that the sitemap lists`);
  else add("indexable", "warn", `"${directives}"`);

  add("lang", facts.lang ? "pass" : "warn", facts.lang ?? "missing <html lang>");
  add("viewport", first("viewport") ? "pass" : "warn", first("viewport") || "missing viewport meta");
  add("h1", facts.h1 === 1 ? "pass" : "warn", plural(facts.h1, "<h1> element"));

  const missing = ["og:title", "og:description", "og:image", "og:url", "og:type"].filter((key) => !first(key));
  const image = first("og:image");
  if (image && !/^https?:\/\//i.test(image)) add("open-graph", "fail", `og:image is not an absolute URL: ${image}`);
  else if (missing.length > 0) add("open-graph", "warn", `missing ${missing.join(", ")}`);
  else add("open-graph", "pass", "complete");
  add("twitter-card", first("twitter:card") ? "pass" : "warn", first("twitter:card") || "missing twitter:card");

  const types = new Set<string>();
  let invalid = 0;
  for (const block of facts.jsonLd) {
    try {
      schemaTypes(JSON.parse(block), types);
    } catch {
      invalid++;
    }
  }
  if (invalid > 0) add("json-ld", "fail", `${plural(invalid, "JSON-LD block")} failed to parse`);
  else if (types.size === 0) add("json-ld", "warn", "no JSON-LD structured data in the HTML");
  else add("json-ld", "pass", [...types].sort().join(", "));

  const alt = `${facts.imagesWithoutAlt}/${facts.images} <img> elements lack an alt attribute`;
  add("image-alt", facts.imagesWithoutAlt === 0 ? "pass" : "warn", alt);

  const text = `${plural(facts.words, "word")} in the HTML before JavaScript runs`;
  add("raw-text", facts.words >= 50 ? "pass" : "warn", text);

  const languages = facts.links
    .filter((link) => link.rel === "alternate" && link.hreflang)
    .map((link) => link.hreflang);
  if (languages.includes("x-default")) add("hreflang", "pass", languages.join(", "));
  else if (languages.length > 0) add("hreflang", "warn", `${languages.join(", ")} (no x-default)`);

  const markdown = facts.links.find((link) => link.rel === "alternate" && link.type === "text/markdown");
  add("markdown-alternate", "info", markdown?.href ?? 'no <link rel="alternate" type="text/markdown">');
  return { url, title, description, canonical, checks };
}

function duplicates(id: string, label: string, values: string[]): Check {
  const counts = new Map<string, number>();
  for (const value of values) if (value) counts.set(value, (counts.get(value) ?? 0) + 1);
  const repeated = [...counts].filter(([, count]) => count > 1).map(([value, count]) => `"${value}" x${count}`);
  return repeated.length > 0
    ? check(id, "warn", `duplicate ${label}: ${repeated.join("; ")}`)
    : check(id, "pass", `no duplicate ${label} in the sample`);
}

// ---------------------------------------------------------------------------
// Agent readiness
// ---------------------------------------------------------------------------

function linkCheck(header: string | null): Check {
  if (!header) return check("agent.link-headers", "warn", "the home page sends no Link response header");
  const found = new Set<string>();
  for (const value of header.split(/,(?=\s*<)/)) {
    const rels = (/;\s*rel\s*=\s*"?([^";]+)"?/i.exec(value)?.[1] ?? "").toLowerCase().split(/\s+/);
    const markdown = /;\s*type\s*=\s*"?text\/markdown/i.test(value);
    for (const rel of rels) if (AGENT_RELS.includes(rel) || (rel === "alternate" && markdown)) found.add(rel);
  }
  return found.size > 0
    ? check("agent.link-headers", "pass", `rel ${[...found].join(", ")}`)
    : check("agent.link-headers", "warn", `no agent discovery relation in: ${header}`);
}

async function markdownCheck(urls: string[]): Promise<Check> {
  const results = await mapPool(urls, async (url) => {
    const response = await get(url, "text/markdown");
    const labelled = response?.status === 200 && response.type === "text/markdown";
    // A header rule can label the HTML page as Markdown. Only a Markdown body counts.
    const mislabelled = labelled && /^\s*<(!doctype|html)\b/i.test(response.body);
    const served = labelled && !mislabelled;
    const vary =
      served &&
      response.headers
        .get("vary")
        ?.split(",")
        .some((field) => field.trim().toLowerCase() === "accept");
    return { served, vary, mislabelled };
  });
  const served = results.filter((result) => result.served).length;
  const vary = results.filter((result) => result.vary).length;
  const mislabelled = results.filter((result) => result.mislabelled).length;
  const detail =
    `Accept: text/markdown returned Markdown for ${served}/${urls.length} probed pages` +
    (mislabelled > 0 ? `, ${mislabelled} with an HTML body labelled text/markdown` : "");
  if (served < urls.length) return check("agent.markdown-negotiation", "warn", detail);
  if (vary < served)
    return check("agent.markdown-negotiation", "warn", `${detail}, ${served - vary} without Vary: Accept`);
  return check("agent.markdown-negotiation", "pass", `${detail}, each with Vary: Accept`);
}

function json(validate: (value: Record<string, unknown>) => Validation): Validator {
  return (file) => {
    try {
      const value: unknown = JSON.parse(file.body);
      if (!value || typeof value !== "object" || Array.isArray(value)) return "not a JSON object";
      return validate(value as Record<string, unknown>);
    } catch {
      return "invalid JSON";
    }
  };
}

function requires(strings: string[], lists: string[] = []): Validator {
  return json((value) => {
    const absent = [
      ...strings.filter((key) => value[key] === undefined || value[key] === ""),
      ...lists.filter((key) => !Array.isArray(value[key]) || value[key].length === 0),
    ];
    return absent.length > 0 ? `missing or empty: ${absent.join(", ")}` : null;
  });
}

const validateAiCatalog = json((value) => {
  if (typeof value.specVersion !== "string" || !/^\d+\.\d+$/.test(value.specVersion)) {
    return "specVersion must be a Major.Minor string";
  }
  if (!Array.isArray(value.entries)) return "entries must be an array";
  for (const [index, entry] of value.entries.entries()) {
    if (!entry || typeof entry !== "object" || Array.isArray(entry)) return `entries[${index}] must be an object`;
    if (typeof entry.identifier !== "string" || !entry.identifier.trim()) {
      return `entries[${index}].identifier must be a non-empty string`;
    }
    if (typeof entry.type !== "string" || !entry.type.trim()) {
      return `entries[${index}].type must be a non-empty string`;
    }
    const hasUrl = Object.hasOwn(entry, "url");
    if (hasUrl === Object.hasOwn(entry, "data")) {
      return `entries[${index}] must contain exactly one of url or data`;
    }
    if (hasUrl && (typeof entry.url !== "string" || !entry.url.trim())) {
      return `entries[${index}].url must be a non-empty string`;
    }
  }
  return value.entries.length === 0
    ? check("agent.ai-catalog-scanner", "warn", "isitagentready.com expects a non-empty entries array")
    : null;
});

/** Optional discovery files. An absent file is `info`, because each one applies only to some site types. */
const AGENT_FILES: [id: string, path: string, valid: Validator][] = [
  ["agent.llms-txt", "/llms.txt", (file) => (/^\s*#\s+\S/.test(file.body) ? null : "does not start with an H1 title")],
  [
    "agent.api-catalog",
    "/.well-known/api-catalog",
    (file) =>
      requires([], ["linkset"])(file) ??
      (file.type === "application/linkset+json"
        ? null
        : `type ${file.type || "unknown"}, expected application/linkset+json`),
  ],
  [
    "agent.mcp-server-card",
    "/.well-known/mcp/server-card.json",
    json((value) => {
      const info = value.serverInfo as { name?: unknown } | undefined;
      return value.name || info?.name ? null : "missing name";
    }),
  ],
  ["agent.a2a-agent-card", "/.well-known/agent-card.json", requires(["name", "version"], ["supportedInterfaces"])],
  ["agent.ai-catalog", "/.well-known/ai-catalog.json", validateAiCatalog],
  ["agent.oauth-protected-resource", "/.well-known/oauth-protected-resource", requires(["resource"])],
  ["agent.oauth-authorization-server", "/.well-known/oauth-authorization-server", requires(["issuer"])],
  ["agent.openid-configuration", "/.well-known/openid-configuration", requires(["issuer"])],
  ["agent.web-bot-auth", "/.well-known/http-message-signatures-directory", requires([], ["keys"])],
];

async function fileChecks(id: string, path: string, valid: Validator): Promise<Check[]> {
  const file = await get(new URL(path, base), "*/*");
  if (file?.challenged) return [check(id, "info", `${path} unverified (bot challenge)`)];
  if (!file || file.status !== 200 || isHtml(file)) return [check(id, "info", `${path} absent`)];
  const result = valid(file);
  if (typeof result === "string") return [check(id, "fail", `${path}: ${result}`)];
  const pass = check(id, "pass", `${path} (${file.type || "unknown type"})`);
  return result ? [pass, result] : [pass];
}

/** Validate the Agent Skills discovery index, and compare each digest with the artifact that the site serves. */
async function skillsCheck(siteOrigin: string | null): Promise<Check> {
  const id = "agent.agent-skills";
  const path = "/.well-known/agent-skills/index.json";
  const file = await get(new URL(path, base), "application/json");
  if (file?.challenged) return check(id, "info", `${path} unverified (bot challenge)`);
  if (!file || file.status !== 200 || isHtml(file)) return check(id, "info", `${path} absent`);
  const shape = requires([], ["skills"])(file);
  if (shape) return check(id, "fail", `${path}: ${shape}`);
  const indexed = (JSON.parse(file.body) as { skills: unknown[] }).skills;
  const skills = indexed.slice(0, MAX_SKILLS);
  const problems: string[] = [];
  let unverified = 0;
  for (const skill of skills) {
    const entry = (skill && typeof skill === "object" ? skill : {}) as Record<string, unknown>;
    const name = typeof entry.name === "string" ? entry.name : "unnamed";
    const absent = ["name", "type", "description", "url", "digest"].filter((key) => typeof entry[key] !== "string");
    if (absent.length > 0) {
      problems.push(`${name}: missing ${absent.join(", ")}`);
      continue;
    }
    const artifactUrl = URL.canParse(String(entry.url), base.href) ? new URL(String(entry.url), base) : null;
    if (!artifactUrl || ![base.origin, siteOrigin].includes(artifactUrl.origin)) {
      unverified++;
      continue;
    }
    const artifact = await get(onBase(artifactUrl.href) ?? artifactUrl, "*/*");
    if (!artifact || artifact.status !== 200) problems.push(`${name}: artifact ${describeResponse(artifact)}`);
    else if (artifact.truncated) unverified++;
    else if (`sha256:${new Bun.CryptoHasher("sha256").update(artifact.bytes).digest("hex")}` !== entry.digest) {
      problems.push(`${name}: digest does not match the served artifact`);
    }
  }
  if (problems.length > 0) return check(id, "fail", problems.join("; "));
  const notes = [
    `${plural(skills.length - unverified, "skill")} with a matching digest`,
    ...(unverified > 0 ? [`${unverified} on another origin or too large to verify`] : []),
    ...(indexed.length > skills.length ? [`${indexed.length - skills.length} more not checked`] : []),
  ];
  return check(id, "pass", notes.join(", "));
}

// ---------------------------------------------------------------------------
// Main
// ---------------------------------------------------------------------------

const home = await get(base);
if (!home) {
  console.error(`error: ${base.href} is unreachable`);
  process.exit(1);
}

const { checks: site, robots } = robotsChecks(await get(new URL("/robots.txt", base), "text/plain,*/*;q=0.8"));
const sitemap = await loadSitemap(robots?.sitemaps ?? []);
site.push(...sitemapChecks(sitemap));

const missing = await get(new URL(`/probe-missing-${Date.now().toString(36)}`, base));
if (missing?.challenged) {
  const detail = `an unknown path returns a bot challenge (status ${missing.status}), so the status of a missing page is unverified`;
  site.push(check("site.not-found", "warn", detail));
} else {
  site.push(
    missing && missing.status >= 400
      ? check("site.not-found", "pass", `an unknown path returns ${missing.status}`)
      : check("site.not-found", "fail", `an unknown path returns ${missing?.status ?? "no response"} (soft 404)`),
  );
}

const listed = new Set(sitemap.entries.map((entry) => onBase(entry.loc)?.href ?? ""));
const requested = options.pages.map((page) => onBase(page)?.href ?? usage(`invalid --page ${page}`));
const targets = [...new Set([new URL("/", base).href, ...requested, ...samplePages(sitemap, options.sample)])];
const pages = await mapPool(targets, (url) => pageChecks(url, listed.has(url)));
if (pages.length > 1) {
  const titles = pages.map((page) => page.title);
  const descriptions = pages.map((page) => page.description);
  site.push(duplicates("pages.unique-titles", "titles", titles));
  site.push(duplicates("pages.unique-descriptions", "descriptions", descriptions));
  const canonicals = pages.map((page) => page.canonical);
  site.push(duplicates("pages.unique-canonicals", "canonical URLs", canonicals));
}

site.push(linkCheck(home.headers.get("link")), await markdownCheck(targets));
site.push(await skillsCheck(sitemapOrigin(sitemap).origin?.origin ?? null));
site.push(...(await mapPool(AGENT_FILES, ([id, path, valid]) => fileChecks(id, path, valid))).flat());
if (crossOriginRedirects.size) {
  const paths = [...crossOriginRedirects].join(", ");
  site.push(check("site.cross-origin-redirect", "warn", `redirects to other origins were not followed: ${paths}`));
}

// Report challenges first. Every check that read a challenged response is unverified.
const challengedList = [...challengedPaths];
const challengedSample = `${challengedList.slice(0, 12).join(", ")}${challengedList.length > 12 ? ", ..." : ""}`;
site.unshift(
  challengedList.length > 0
    ? check(
        "site.bot-challenge",
        "warn",
        `a firewall answered ${plural(challengedList.length, "path")} with a bot challenge, so those results describe the firewall and not the site: ${challengedSample}`,
      )
    : check("site.bot-challenge", "pass", "no response carried a bot-challenge header"),
);

const summary: Record<Status, number> = { pass: 0, warn: 0, fail: 0, info: 0 };
for (const item of [...site, ...pages.flatMap((page) => page.checks)]) summary[item.status]++;
const report = { target: base.href, summary, site, pages: pages.map(({ url, checks }) => ({ url, checks })) };
console.log(JSON.stringify(report, null, 2));
