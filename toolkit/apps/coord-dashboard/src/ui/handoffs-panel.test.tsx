import { renderToStaticMarkup } from "react-dom/server";
import { MarkdownAsync } from "react-markdown";
import { afterEach, expect, test, vi } from "vitest";

import { handoffMarkdownOptions } from "./handoffs-panel.js";

afterEach(() => vi.unstubAllGlobals());

test("renders local handoff images and keeps remote images as alt text without preloads", async () => {
  const location = new URL("https://coord.localhost/handoffs");
  vi.stubGlobal("document", { baseURI: location.href, location });
  const markdown = [
    "![Remote chart](https://coord.localhost.example/remote-chart.png)",
    "![Remote diagram](//example.com/remote-diagram.png)",
    "![Local chart](/local-chart.png)",
    "![Local diagram](https://coord.localhost/local-diagram.png)",
    "[Read the report](https://example.com/report)",
    '<img src="https://example.com/raw-image.png" alt="Raw HTML image">',
  ].join("\n\n");

  const html = renderToStaticMarkup(
    await MarkdownAsync({ ...handoffMarkdownOptions, children: markdown })
  );

  expect(html).toContain("<p>Remote chart</p>");
  expect(html).toContain("<p>Remote diagram</p>");
  expect(html).not.toContain("remote-chart.png");
  expect(html).not.toContain("remote-diagram.png");
  expect(html).toContain('<img alt="Local chart" src="https://coord.localhost/local-chart.png"');
  expect(html).toContain(
    '<img alt="Local diagram" src="https://coord.localhost/local-diagram.png"'
  );
  expect(html).toContain('<a href="https://example.com/report">Read the report</a>');
  expect(html).not.toContain("raw-image.png");
  expect(html).not.toContain("Raw HTML image");
});
