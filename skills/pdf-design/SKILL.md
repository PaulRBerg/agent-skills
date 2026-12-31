---
compatibility: Builds require a local PDF exporter and a PDF renderer.
metadata:
  runtime: local
name: pdf-design
description:
  Use to design, substantially redesign, or critique PDF reports, briefs, one-pagers, and proposals. Develops editorial
  art direction, typography, page layouts, and data graphics. For builds, exports the PDF and inspects the rendered
  pages.
---

# PDF Design

Find a visual idea in the subject that helps the reader see what matters. Carry it from the opening page through the
densest part of the document.

## Establish the brief

User instructions take precedence over this skill. Routine PDF operations such as extraction, OCR, merging, and form
filling fall outside its scope.

- For a critique or plan, inspect the available material without changing files. Identify the pages, the effect on the
  reader, and the most useful revisions. Stop there.
- For a build or redesign, inspect the sources, existing pages, brand rules, assets, and export workflow. Use a local
  PDF exporter and renderer for the build checks. Keep the existing toolchain and preserve the originals. Produce and
  deliver the actual PDF.
- Identify who reads the document, in what setting, and what they need to decide, understand, or find. Establish the
  format, page budget, and distribution requirements. State material assumptions before building. Keep design
  exploration internal unless the user asks for options.
- Preserve the brand and supplied assets. Use artwork with verified rights and retain required credits. Keep final text
  exact. Preserve data, signs, precision, units, sources, notes, and qualifications. Never invent evidence or fill gaps
  with plausible figures.

## Direct the sequence

Give each page a job. In a proposal, the reader might first compare sites, then inspect access at the preferred site,
then verify costs. Let the first page start that work unless a separate cover serves a purpose. Give a complex
comparison room to stand alone. Let quieter pages separate demanding sections.

Choose one feature of the material to organize the pages. For a theatre renovation, use a section drawing through the
auditorium to locate changes. On interior pages, enlarge the relevant portion beside each sightline study. Reuse its
seat labels in the cost schedule.

Mentally hide the title and logo on an interior page. Can a reader still see what makes this project distinctive? If a
row of equal boxes hides priorities, replace it with a single comparison on a common scale. If a stock photograph says
little, give its space to a detail that answers the reader's question.

When deciding how to fit a comparison, sequence photographs, or paginate dense tables, read the
[page studies](references/page-studies.md). To see how alignment reveals which option meets a deadline, inspect the
[ferry comparison](examples/ferry-comparison.png). Adapt the spatial decisions to the brief.

## Compose with real material

Prototype the hardest page first. Include the longest heading, widest figures, and actual notes. Export it at the
intended size before extending the layout.

- **Type.** Start with a paragraph. For Latin print text, try 10–12 pt body type with line spacing of 120–145% of the
  type size. Choose a comfortable line length within 45–90 characters including spaces. Adjust for the face, script,
  audience, and reading distance. Check at actual size.
- **Grid.** Set column widths from that paragraph. Align headings, figures, captions, and notes to a few shared edges.
  Use more space between subjects than between related elements. Leave open space where the eye should pause.
- **Hierarchy.** Give display type, headings, body text, captions, and data distinct roles. Test the order at a glance.
  If a running heading competes with the finding, reduce its weight or move it into the margin.
- **Color.** Draw the palette from the brand or material. Give emphasis colors consistent meanings. Pair color with
  labels, shapes, or line styles so the distinctions survive grayscale.
- **Art.** Crop around the detail that carries the evidence. Keep enough context to establish scale and location. Use a
  diagram to expose a hidden relationship. Keep perspective, stroke weight, and annotation style consistent across
  illustrations. Leave a quiet area for labels.

## Show the evidence

Use charts for patterns and tables for lookup. When the evidence supports a clear finding, state it in the chart title.
Otherwise name the comparison. Show the period, population, units, and relevant uncertainty. Label series directly where
space permits. Check that scales and baselines support a fair comparison. When bar length represents magnitude, start
the bars at zero.

Give row labels enough room to wrap. Align numbers by decimal point or right edge with tabular figures. Distinguish zero
from missing data. Repeat column headings and units on continuation pages. Keep subtotals with the rows they summarize
when possible.

## Control the page breaks

Reserve space for running heads, page numbers, footers, and variable footnotes before flowing the text. Keep headings
with the first lines that follow. Avoid single lines of a paragraph at either side of a break. Keep captions beside
their figures and footnotes on the page of the reference.

Test long names, URLs, and rows near the bottom edge. If material overflows, reflow the section, widen the column, or
move a complete group to the next page. If a row exceeds a page, split it at a meaningful boundary and repeat its
identifier. Preserve legibility and all required content. Flag incompatible constraints before sacrificing either.

## Export for the reader

- Structure the source with real headings, lists, and table headers. Set the document title and language. Give
  meaningful images alternative text and mark decoration as artifacts. Include a text equivalent for complex graphics.
- Keep text selectable and embed fonts where licensing permits. Export tags and preserve logical reading order through
  columns, sidebars, and notes. For longer screen documents, add bookmarks and link the contents to section openings.
- For print, follow the provider's specifications for trim, bleed, binding margins, resolution, color profiles, and
  export settings. Identify any missing requirements that limit print verification.

## Inspect the exported PDF

1. Render the exported file. View all pages together as thumbnails in reading order. Look for accidental blanks,
   monotonous layouts, abrupt density changes, and inconsistent margins.
2. Inspect every page of a short document at full size. For longer documents, inspect all affected pages and every
   unique layout at full size. Include the first and last pages and both sides of section breaks and continuations.
   Check pagination, wrapping, clipping, collisions, and contrast. Zoom into illustrations and charts to inspect fine
   lines, labels, and image detail.
3. Check page dimensions, font embedding, substitutions, and missing glyphs. Compare the exported text, data, and notes
   against the sources. Test links, bookmarks, and cross-references.
4. Check accessibility separately. Inspect tags, table header associations, and alternative text. Follow the reading
   order with assistive technology or a structure viewer. Check that each column finishes before the next starts. Test
   keyboard focus order for links and controls.

## Completion

Correct defects in the source. Export again and repeat affected checks, including downstream pages after reflow. Deliver
the PDF with a brief account of the direction, checks, pages inspected, and remaining limitations. Identify any checks
you could not run. Avoid claims of accessibility or print compliance without independent validation.
