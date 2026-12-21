async function browserFetch() {
  // Pass verbatim as the page-evaluate function of a browser automation tool, on a page of the audited origin.
  // The requests use the browser session, so a firewall that challenges non-browser clients lets them pass.
  // To read more paths, add them to PATHS in the copy that you pass.
  const PATHS = [
    "/robots.txt",
    "/sitemap.xml",
    "/llms.txt",
    "/.well-known/agent-skills/index.json",
    "/.well-known/api-catalog",
    "/.well-known/mcp/server-card.json",
    "/.well-known/agent-card.json",
  ];
  const CHALLENGE_HEADERS = ["cf-mitigated", "x-vercel-mitigated"];
  const MAX_SITEMAP_FILES = 5;
  const MAX_SITEMAP_PAGES = 10;
  const missingPath = `/probe-missing-${Date.now().toString(36)}`;

  async function read(path, accept) {
    try {
      const response = await fetch(location.origin + path, {
        mode: "same-origin",
        cache: "no-store",
        headers: accept ? { accept } : {},
      });
      const body = await response.text();
      const header = (name) => response.headers.get(name) ?? undefined;
      return {
        path,
        status: response.status,
        type: (header("content-type") ?? "").split(";")[0].trim().toLowerCase(),
        redirectedTo: response.redirected ? response.url : undefined,
        challenged: CHALLENGE_HEADERS.some((name) => header(name)?.toLowerCase() === "challenge") || undefined,
        link: header("link"),
        vary: header("vary"),
        robotsTag: header("x-robots-tag"),
        body,
      };
    } catch (error) {
      return { path, error: String(error), body: "" };
    }
  }

  /** A URL from robots.txt or a sitemap, as a path on the audited origin. */
  function onOrigin(value) {
    try {
      const url = new URL(value.trim(), location.origin);
      if (url.protocol !== "http:" && url.protocol !== "https:") return null;
      return url.pathname + url.search;
    } catch {
      return null;
    }
  }

  const home = await read("/");
  const files = await Promise.all([...PATHS, missingPath].map((path) => read(path)));
  const robots = files[0];
  const declared = [...robots.body.matchAll(/^\s*sitemap\s*:\s*(\S+)/gim)].map((match) => onOrigin(match[1]));
  const sitemapPaths = [...new Set(declared.filter((path) => path && !PATHS.includes(path)))];
  // PATHS already includes /sitemap.xml.
  const sitemaps = await Promise.all(sitemapPaths.slice(0, MAX_SITEMAP_FILES - 1).map((path) => read(path)));
  const listed = [files[1], ...sitemaps]
    .filter((file) => file.status === 200 && !file.challenged)
    .flatMap(({ body, type }) => {
      if (/<urlset\b/i.test(body)) return [...body.matchAll(/<loc>\s*([^<\s]+)\s*<\/loc>/gi)].map((match) => match[1]);
      if (type !== "text/plain") return [];
      return body
        .split("\n")
        .map((line) => line.trim())
        .filter((line) => /^https?:\/\/\S+$/i.test(line) && URL.canParse(line));
    })
    .map(onOrigin);
  const pagePaths = [...new Set(listed.filter((path) => path && path !== "/"))].slice(0, MAX_SITEMAP_PAGES);
  const pages = await Promise.all(pagePaths.map((path) => read(path)));
  const markdown = await Promise.all(["/", ...pagePaths].map((path) => read(path, "text/markdown")));

  /** Drop the body. Keep the facts that show what the site served. */
  function summarize(file) {
    const { body, ...facts } = file;
    if (file.error) return facts;
    const html = file.type === "text/html" || /^\s*<(!doctype|html)\b/i.test(body);
    return {
      ...facts,
      bytes: body.length,
      title: html ? (/<title[^>]*>([^<]*)<\/title>/i.exec(body)?.[1] ?? "").trim() : undefined,
      // An unknown path or a missing file that returns the home document is an app-shell fallback.
      sameAsHome: (html && file.path !== "/" && body === home.body) || undefined,
      start: html ? undefined : body.slice(0, 300),
    };
  }

  return {
    origin: location.origin,
    missingPath,
    responses: [home, ...files, ...sitemaps, ...pages].map(summarize),
    // `htmlBody` marks an HTML page that a header rule labelled as Markdown.
    markdown: markdown.map(({ path, status, type, vary, error, body }) => ({
      path,
      status,
      type,
      vary,
      error,
      htmlBody: /^\s*<(!doctype|html)\b/i.test(body) || undefined,
    })),
  };
}
