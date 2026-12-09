---
argument-hint: "[debrief [<slug>] | <topic>]"
name: html-playground
description:
  Use to build interactive single-file HTML playgrounds, explorers, or tools with visual controls, live preview, and
  prompt copy-out, or to save the current task's findings as an interactive HTML debrief/report.
---

# HTML Playground Builder

Build a self-contained interactive HTML explorer with controls, live preview, and a copyable natural-language prompt.

Use **debrief mode** when the user asks for a debrief or a saved HTML findings/report from the current task, or invokes
`debrief [<slug>]`. Otherwise, build a general playground.

## Workflow

1. Infer the audience, decisions, and required states. Explicit requirements override the defaults below. Existing
   design systems override them, except the layout and theme defaults.
2. Read exactly one closest template and adapt it:
   - `templates/design-playground.md`
   - `templates/data-explorer.md`
   - `templates/concept-map.md`
   - `templates/document-critique.md`
   - `templates/diff-review.md`
   - `templates/code-map.md`
3. Write one HTML file with inline CSS and JavaScript and no external runtime dependencies. Apply
   [Visual-First Content](#visual-first-content) to everything that the page shows.
4. Open it in a desktop browser, interact with every control and preset, and verify live preview, prompt output, copy
   feedback, empty/error states, and keyboard usability. Fix rendered defects before completion.
5. Audit the visible text in the render. List each sentence, caption, helper line, and legend. Keep a line only when
   [Visual-First Content](#visual-first-content) lets it stay. Replace or remove the other lines, then render again.
   Confirm that each cue remains understandable without the text that it replaced.

## Debrief Mode

Persist current-task evidence as an interactive HTML report at `./.ai/debriefs/<slug>/index.html`.

- Derive a short topical kebab-case slug when omitted.
- Write only inside the selected debrief directory. If an inferred slug already exists, choose a collision-free semantic
  qualifier, falling back to a timestamp suffix, and continue without overwriting. If the user explicitly supplied the
  slug, stop and ask whether to overwrite or choose a new slug.
- Use only evidence present in the current task: real findings, paths, verified locations, metrics, decisions, and
  unresolved risks. Do not invent filler.

Before step 1, run the bundled preparer from the target repository:

```sh
bash <skill-dir>/scripts/prepare-debrief.sh <slug>
```

Use its `DEBRIEFS_DIR`, `DEBRIEF_PATH`, and `EXISTS` output. When `EXISTS` is true for an inferred slug, derive a unique
slug and rerun the preparer before writing. When it is true for an explicit slug, request the choice defined above.
Relay slug-validation errors and stop.

Then follow the workflow. Write to `DEBRIEF_PATH`. Use a template matched to the evidence and an evidence view alongside
the controls and presets. Before completion, also verify that every claim traces to the task transcript or tool evidence
and that the output contains no placeholders. Then run `open "$DEBRIEF_PATH"`.

## Visual-First Content

Communicate with visual form before words. Visible text needs a reason that a visual cue cannot serve. Apply this rule
to general playgrounds and to debriefs.

Before you write a sentence, decide what the content tells the reader. Then give the content this form:

| Content                | Visual form                                  |
| ---------------------- | -------------------------------------------- |
| State or severity      | Icon with color and shape                    |
| Quantity or comparison | Meter, bar, sparkline, or chart on one scale |
| Category               | Icon chip or color tag                       |
| Sequence or time       | Numbered flow or proportional timeline       |
| Relation or structure  | Diagram with labeled nodes                   |
| Concept                | Illustration or annotated example            |
| Interactivity          | Control shape, hover state, and cursor       |
| Secondary detail       | Tooltip or collapsed disclosure              |

Keep these kinds of text: names, values with units, action labels, recovery steps in errors, code, verbatim evidence,
and the generated prompt. Also keep text that a requirement demands and content that the user supplied or requested.
Replace every other string with a visual cue, move it behind a tooltip or a disclosure, or remove it. Question these
defaults first: intro paragraphs, section descriptions, helper lines under controls, status sentences, chart captions,
legends, and prose that repeats a graphic.

- Draw icons and graphics as inline SVG. The file must not load an external icon library. Do not use emoji as icons
  unless the design system does.
- Give repeated items, navigation, and control groups icons. Give each explanatory section a graphic that shows its
  content. Prefer that graphic to a motif that only decorates the space around text.
- Use one cue for one meaning. Pair color with a shape or an icon. When space permits, label chart marks directly.
- When a cue replaces visible text, keep that text as the accessible name or in a tooltip.
- Decoration must not look like data.
- In debrief mode, apply the table to each finding before you write prose about it. Draw each graphic only from task
  evidence. Keep paths, metrics, and quotations exact.
- When the user asks for less text, convert or remove text. Do not only restyle it. When the user asks for more
  explanation, add a diagram or an annotated example first, and keep the existing graphics.

## Opinionated Defaults

Use these layout and theme defaults unless the user specifies otherwise. Product context does not override them:

- a desktop-browser layout. Do not implement or inspect responsive/mobile behavior.
- one polished theme that matches the system appearance: light when the system uses light mode, dark otherwise. Do not
  add a second theme, a theme toggle, or a `prefers-color-scheme` variant. On macOS,
  `defaults read -g AppleInterfaceStyle` prints `Dark` in dark mode and fails in light mode.

Use these other defaults when product context does not indicate otherwise:

- controls beside a live preview, with prompt output below.
- system UI font, monospace code/values, minimal chrome. Icons and graphics that carry content are not chrome.
- sensible non-empty initial state and 3–5 cohesive named presets.
- one state object, one update path, and immediate preview/prompt refresh.
- controls grouped by concern, with advanced controls collapsed.
- prompt text that explains the desired outcome in natural language and mentions only non-default choices.

## Invariants

- No Apply button: relevant changes render immediately.
- The prompt is actionable without seeing the playground and is not a raw state dump.
- Copy has visible transient feedback and a usable fallback when the Clipboard API fails.
- Standardize copy microcopy as `Copy prompt`, then `Copied`. On failure, show `Copy failed — select the prompt below`.
- Presets update controls, preview, and prompt consistently.
- Do not add controls that do not affect either the preview or the generated prompt.

## Completion

Completion requires the self-contained file and rendered, interactive inspection evidence. Keep generated prompts free
of decorative icons unless the requested content needs them.

- Playground: finish with `### ✨ Playground ready`, the linked artifact, and a compact
  artifact/controls/desktop-browser/copy-fallback table.
- Debrief: also require evidence-grounded content at the selected path and collision handling that never silently
  overwrites. Finish with `### 📊 Debrief ready — <title>`, the clickable absolute path, `Opened in desktop browser`,
  and one compact line naming the evidence view and presets. Keep preparer `KEY=VALUE` output, paths, and slug errors
  exact and undecorated.
