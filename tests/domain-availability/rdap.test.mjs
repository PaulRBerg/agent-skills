import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { runInNewContext } from "node:vm";

const script = readFileSync(new URL("../../skills/domain-availability/scripts/rdap.js", import.meta.url), "utf8");
const directory = JSON.stringify({
  services: [
    [["uk"], ["https://uk.example/"]],
    [["co.uk"], ["http://unused.example/", "https://registry.example/v1/"]],
  ],
});

function lookup(domain, fetch, innerText = directory) {
  return runInNewContext(`(${script})()`, {
    URL,
    AbortSignal,
    location: { href: "https://data.iana.org/rdap/dns.json#task-test/" + encodeURIComponent(domain) },
    document: { body: { innerText } },
    fetch,
  });
}

function reply(status, body, type = "application/rdap+json") {
  return () => new Response(body, { status, headers: { "content-type": type } });
}

test("uses the most specific HTTPS service and returns only exact registration evidence", async () => {
  const record = { objectClassName: "domain", ldhName: "XN--BCHER-KVA.CO.UK", entities: [{ name: "private" }] };
  const result = await lookup("Bücher.CO.UK.", (url, options) => {
    assert.equal(url, "https://registry.example/v1/domain/xn--bcher-kva.co.uk");
    assert.equal(options.credentials, "omit");
    return Response.json(record);
  });
  assert.equal(result.result, "registered");
  assert.equal(result.host, "xn--bcher-kva.co.uk");
  assert.ok(!JSON.stringify(result).includes("private"));
});

test("accepts a registry negative answer without declaring the name available", async () => {
  for (const body of ["", '{"errorCode":404}']) {
    assert.equal((await lookup("name.co.uk", reply(404, body))).result, "no-match");
  }
});

test("leaves challenges, mismatches and failed requests inconclusive", async () => {
  for (const fetch of [
    reply(200, "<html>Verify you are human</html>", "text/html"),
    reply(404, "<html>Not found</html>", "text/html"),
    reply(404, '{"errorCode":403}'),
    reply(429, '{"errorCode":429}'),
    reply(200, '{"objectClassName":"domain","ldhName":"other.co.uk"}'),
    reply(200, "invalid JSON"),
    () => Promise.reject(new TypeError("fetch failed")),
  ]) {
    assert.equal((await lookup("name.co.uk", fetch)).result, "unknown");
  }
});

test("sends no query for invalid names or missing registry data", async () => {
  let requests = 0;
  const fetch = () => requests++;
  for (const domain of ["", "co", "a..uk", "-bad.uk", "user@name.uk", "name.uk/private", "127.0.0.1"]) {
    assert.equal((await lookup(domain, fetch)).result, "invalid");
  }
  assert.equal((await lookup("example.test", fetch)).result, "unknown");
  assert.equal((await lookup("name.uk", fetch, "Access denied")).result, "unknown");
  assert.equal(requests, 0);
});
