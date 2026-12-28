async function checkDomain() {
  const page = new URL(location.href);
  if (page.origin !== "https://data.iana.org" || page.pathname !== "/rdap/dns.json") {
    return { result: "unknown", reason: "Expected the IANA RDAP directory" };
  }

  const input = page.hash.match(/^#task-[\w-]+\/(.+)$/)?.[1];
  if (!input || /[@:/?#\\]|%(?![\da-f]{2})/i.test(input)) return { result: "invalid" };
  const host = URL.parse(`https://${input}`)?.hostname.replace(/\.$/, "");
  if (!host || host.length > 253 || !/\.[a-z][a-z0-9-]*$/.test(host)) return { result: "invalid" };
  const labels = host.split(".");
  if (labels.some((label) => !/^[a-z0-9-]{1,63}$/.test(label) || label.startsWith("-") || label.endsWith("-"))) {
    return { result: "invalid" };
  }

  const evidence = { host, result: "unknown" };
  try {
    const { services } = JSON.parse(document.body.innerText);
    for (let i = 1; i < labels.length; i++) {
      const suffix = labels.slice(i).join(".");
      const service = services.find(([zones]) => zones.includes(suffix));
      if (!service) continue;
      const base = service[1].find((url) => url.startsWith("https://"));
      if (base) evidence.url = new URL(`domain/${host}`, base).href;
      break;
    }
    if (!evidence.url) return { ...evidence, reason: "No HTTPS registry service" };

    const response = await fetch(evidence.url, {
      cache: "no-store",
      credentials: "omit",
      referrerPolicy: "no-referrer",
      signal: AbortSignal.timeout(5000),
    });
    evidence.http = response.status;
    const type = response.headers.get("content-type")?.split(";")[0].trim().toLowerCase();
    if (type !== "application/rdap+json" && type !== "application/json") return evidence;
    const body = await response.text();
    const record = body ? JSON.parse(body) : null;
    if (response.status === 200 && record?.objectClassName === "domain" && record.ldhName?.toLowerCase() === host) {
      return { ...evidence, result: "registered" };
    }
    // Some registries send a 404 with the RDAP media type and no body.
    if (response.status === 404 && (record?.errorCode === 404 || (!body && type === "application/rdap+json"))) {
      return { ...evidence, result: "no-match" };
    }
    return evidence;
  } catch (error) {
    return { ...evidence, reason: error.name };
  }
}
