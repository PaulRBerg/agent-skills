---
metadata:
  runtime: local
name: docx-design
description:
  Create editable Microsoft Word documents or edit and restyle DOCX layouts. Use for typography, page layout, and
  pagination in contracts, letters, reports, and other Word files. Skip content-only edits, protected form filling, and
  PDF-only tasks.
---

# Word document design

User instructions take precedence over this skill. Deliver an editable DOCX that reads well on paper and on screen.

## Establish the brief

Identify the reader, document type, language, and paper size. Inspect the source file and any template or visual
reference before editing. Follow the user's template or reference where it differs from the defaults below. Measure
margins, type, spacing, and alignment from the reference. Never copy private information, signatures, comments, or
metadata from a design reference.

For a restyle, preserve the wording, order, numbering, and legal effect of the source. Keep fields, bookmarks,
cross-references, comments, and tracked changes intact unless the user requests changes. Respect form protection. If the
task only requires filling a protected form, leave its layout alone.

## Choose the typography

Choose the typeface for the document's purpose and script. Start with one family that has true bold and italic faces.

- For contracts and formal correspondence, try a familiar serif such as Cambria or Times New Roman.
- For a long report, try a text serif such as Georgia with generous line spacing.
- For a technical brief or dense tables, try a sans serif such as Aptos with distinct numerals.

Check font availability in the authoring and rendering environments. Prefer faces available to the recipient. Test the
actual accents, symbols, and numerals in each weight. If a face lacks glyphs, choose a compatible family and check the
line breaks again.

Use black or charcoal text on white. Establish hierarchy with size, weight, alignment, and space. Leave more space above
a heading than below it. Keep body text left-aligned unless the brief requires justification.

If color serves a specific purpose, use one muted accent sparingly. Preserve the distinction in grayscale. Avoid
banners, cards, badges, decorative icons, and large colored fills.

## Starting layout for a formal agreement

Adapt these values to the brief, typeface, and text length. Use only the elements the document needs.

| Element                   | Word settings                                                             |
| ------------------------- | ------------------------------------------------------------------------- |
| Page                      | A4 portrait with 60 pt top and bottom margins and 72 pt side margins      |
| Body                      | Black serif, 11.5 pt on 16 pt lines, 8 pt after each paragraph            |
| Title                     | Centered, 20 pt bold                                                      |
| Subtitle                  | Centered, 11.5 pt regular                                                 |
| Status and running footer | 9 pt gray, with live PAGE and NUMPAGES fields in the footer               |
| Section heading           | Left-aligned, 14 pt bold, 0.5 pt light gray bottom border, Keep with next |
| Numbered clause           | 28 pt hanging indent when the labels fit                                  |

Increase line spacing if the tallest glyphs clip. Widen the hanging indent if long clause numbers crowd the text.

## Build the Word layout

- Set named Word styles for each role. Use Normal, Title, Subtitle, and the built-in Heading levels where applicable.
  Set paragraph spacing in the styles. Remove unwanted theme colors and direct formatting without losing emphasis.
- Use native numbering and aligned tab stops for new clauses. Avoid alignment with spaces or repeated blank paragraphs.
  Keep text in the document flow. Do not flatten pages into images.
- Enable widow and orphan control. Keep each heading with its first paragraph. Avoid chaining entire sections together.
- Use editable Word tables. Fit columns within the text area. Align numbers by decimal point or right edge. Repeat
  header rows across pages. Keep short rows intact and allow rows taller than a page to split.
- Set cell alignment separately from table placement. Center short labels and category names horizontally and
  vertically. Left-align longer text with consistent cell margins so wrapped lines share a common edge. In compact rows,
  center the text vertically. Check that the longest label fits and that text clears adjacent cells.
- Leave clear space above each handwritten signature and date, especially below a table. For a standalone signature row,
  start with 18–24 pt of paragraph spacing before it. In tables, adjust the minimum row height and cell alignment. At
  print size, check that each person can sign without crossing a border or adjacent text. Keep each signature line,
  name, role, and date together. Use a borderless table for parallel signatories when both blocks fit comfortably.
- Put running information in Word headers and footers. Check section links and page numbering after section breaks.

## Verify the saved file

Reopen the saved DOCX in the authoring environment and update pagination fields. Check that the text, styles, lists, and
tables remain editable. Compare the saved content with the source and requested edits, including headers, footnotes,
tables, and annexes. For legal documents, check party names, identifiers, dates, amounts, clause numbers, references,
and signature fields.

Render the saved DOCX and inspect every page at reading size. Check font substitution, margins, line endings, heading
placement, table breaks, signature space, and footer clearance. Look for clipped text and blank pages. Correct defects
in the DOCX and repeat the checks after reflow.

Deliver the editable file. Identify the renderer and disclose any unverified details. If rendering is unavailable,
complete the structural and content checks and report that visual verification remains open.
