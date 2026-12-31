---
compatibility:
  Designed for Codex and Claude Code. Prefer the chromium-browser skill for rendered verification when available,
  otherwise the host's DevTools/browser tool.
metadata:
  runtime: local
name: frontend-design
skill-dependencies:
  - chromium-browser
description:
  Use when creating or substantially redesigning web interfaces, landing pages, dashboards, components, or other
  frontend UI where visual direction and implementation quality matter. Produces subject-specific art direction,
  accessible code, and rendered visual verification.
---

# Frontend Design

Create a working frontend with a clear, subject-specific point of view. Use the rendered UI in a desktop browser to
verify the result.

## Contract

- For a critique, review, or design plan, inspect the relevant product and report the direction without editing files.
- For a build or redesign, make the requested in-scope changes and run local, non-destructive validation.
- Treat explicit user direction, supplied references, repository instructions, existing product behavior, and the local
  design system as authoritative. Fidelity requests override this skill's defaults.
- Preserve the stack and working behavior. Do not replace the framework or design system, add dependencies, or invent
  features unless the request requires it.
- Preserve distinctive existing artwork and useful visual cues during redesigns. Before replacing them, verify that the
  replacement retains their contribution to identity, comprehension, or interaction.
- Communicate with visual form before words. Use icons, color with shape, meters, charts, diagrams, and illustrations.
  Visible text needs a reason that a visual cue cannot serve.
- In a redesign, treat existing explanatory text as material, not as fixed content. When the meaning survives, convert
  that text into visual form or shorten it. Keep data values, required text, and text that the user marked as final.
- Choose original SVG authored in code or stock imagery when it supports the art direction. Generate other media only
  when the request requires it.
- Make the smallest defensible assumption when the subject, audience, or page job is missing. State it before building.
  Ask only when the answer would materially change scope or identity.

## Layout and Theme Defaults

Treat every build as a one-off page for a specific purpose. Apply these defaults unless the user specifies otherwise:

- Build for a desktop browser window only. Do not add a mobile or responsive layout.
- Build one theme only. Do not add a second theme, a theme toggle, or a `prefers-color-scheme` variant.
- Before you choose colors, detect the system appearance. Use a light theme only when the system uses light mode.
  Otherwise, use a dark theme.
- On macOS, run `defaults read -g AppleInterfaceStyle`. It prints `Dark` in dark mode. In light mode, it fails because
  the key does not exist.

When you change an existing surface, keep its working responsive and theme behavior. Do not extend it to new work unless
the user asks.

## Workflow

### 1. Read the product before drawing the page

Inspect the affected route or component, neighboring UI, tokens, typography, assets, dependencies, and repository
validation commands. Identify:

- the concrete subject and audience.
- the screen's single primary job and content hierarchy.
- what each part of the content tells the user: a name, a value, an action, a state, a quantity, a sequence, or a
  relation.
- the existing visual language and interaction conventions.
- the required viewports, themes, states, and accessibility constraints.

Use real product content and supplied assets wherever possible. If copy is missing, write only the names, values, and
action labels that the user needs to act. Do not write text to fill space or to explain what a visual cue can show.

### 2. Set one art direction

Before coding, define a compact direction:

- **Thesis:** one sentence connecting the visual idea to the subject and screen job.
- **System:** role-based color tokens, explicit type roles and scale, spacing and density, and deliberate layout and
  alignment choices.
- **Signature:** one memorable element drawn from the domain's objects, workflows, data shapes, environments, or
  language.
- **Risk:** one deliberate departure from the obvious solution, with a reason it serves this brief.
- **Visual vocabulary:** the cues that carry state, progress, quantity, category, and sequence on this surface. Use one
  cue for one meaning.
- **Motion and copy:** when motion helps, how the remaining copy speaks, and where restraint matters.

Adapt this direction to existing brand constraints instead of creating a parallel design language. Keep options and
process narration internal unless the user asked to choose among directions. When another agent builds the surface, put
the full direction in its brief. Tell that agent to read this skill and its references.

For builds and substantial redesigns, include subject-specific artwork by default. Use original SVG, an illustration, or
stock imagery for a background, a section transition, or a focal detail. Give repeated items, navigation, and primary
actions icons from the project's icon library. Prefer a graphic that shows the content to a motif that only decorates
the space around text. A diagram, a pictogram, and a timeline show content. Omit artwork only when the brief, a fidelity
request, or the local design system excludes it. A request for a simple page limits the number of elements. It does not
ask for a text-only page. Read [SVG design](references/svg-design.md) when choosing or building an original SVG motif.

When stock imagery suits the direction, use `$chromium-browser` to search Google or [Unsplash](https://unsplash.com/).
If the skill is unavailable, use an available search tool or the host's browser. Open the original source to verify
usage rights and any attribution requirements before using an image. Search results alone do not establish permission to
reuse an asset.

Compose imagery and colorful backgrounds as one palette. Choose complementary colors, deliberate crops, and quiet space
behind text and controls. Avoid generic stock images that could fit any unrelated site.

### 3. Run the anti-default critique

Apply the **subject-swap test**: mentally replace the subject with an unrelated one. Any major choice that still works
unchanged is probably a template default. Revise that choice or justify why it is structurally correct.

Make every visual device earn its place. Cards, pills, gradients, numbering, dividers, oversized type, split heroes,
illustrations, and animation must communicate hierarchy, function, sequence, or subject—not merely decorate. A cue that
carries state, progress, quantity, category, or sequence meets this test. Concentrate expressive force in the signature
and make the surrounding system support it.

Hold text to a stricter test than visual devices. Visible text earns its place as a name, a value, an action label, or a
recovery step in an error. Text that a requirement demands and content that the user supplied or requested also stay.
Replace every other string with a visual cue, move it behind a tooltip or a disclosure, or remove it. Question these
defaults first: status sentences, all-clear messages, row subtitles, helper paragraphs, chart captions, provenance
notes, unrequired disclaimers, and slogans. Read [Visual cues](references/visual-cues.md) for the form that replaces
each kind of text.

Clear delineation is a functional requirement. Borders and containers are valid when they make grouping and ownership
easier to scan. Do not remove useful boundaries merely to make a design flatter or less conventional.

Use concrete patterns as critique prompts, not absolute bans. Question cream backgrounds, italic headline accents,
`01/02/03` section labels, monospace labels, and pill-shaped buttons when the brief does not support them. Apply the
same test to repeated decorative cards, shadows, and section entrance effects. Preserve these choices when they serve
the brief or a clear function. After the first render, identify other unexamined defaults and revise them.

### 4. Build the actual experience

- Follow local components, tokens, styling architecture, and dependency versions before introducing new primitives.
- Match composition to use: operational tools favor scannable information and efficient repeated actions. Editorial or
  marketing surfaces may use a more expressive narrative.
- Make the first viewport establish both identity and primary purpose. For an application or tool, show the real working
  experience rather than wrapping it in an unrequested landing page.
- Make projects, records, and independent panels easy to distinguish with visible borders, surface contrast, and
  spacing. Preserve useful group borders unless a rendered replacement makes the boundaries at least as clear.
- Use cards for related or repeated objects. Use nested containers only when they communicate a real hierarchy.
- Give typography deliberate display, body, and utility roles. Use available fonts first. Do not add a font dependency
  solely for novelty. One or two font families can provide these roles.
- Set the page title, section headings, item titles, and body text together. Make section headings more prominent than
  item titles and less prominent than the page title. Use consistent styles and alignment for peer headings. Keep counts
  and actions secondary. Place each heading closer to its content than to the preceding section.
- Keep body text readable, usually below 80 characters per line. Adjust the measure and line height to the typeface and
  content.
- Before writing copy, [Select visual cues](#select-visual-cues) for each piece of information.
- Keep the remaining copy short and write it from the user's side: specific nouns, active verbs, consistent action
  names, and sentence case. A control's label must describe its result. Give empty and error states a visual treatment
  and one clear next action.
- Render web URLs and Markdown links in page copy as clickable `<a href>` elements with descriptive link text.
- Use familiar controls and the project's icon library. Give unfamiliar icon-only controls accessible names and visible
  tooltips where appropriate. When a cue replaces visible text, keep that text as the accessible name or in a tooltip.
- Motion is optional. When using it, concentrate it where it explains hierarchy or gives useful interaction feedback.
  Respect reduced-motion preferences and ensure the experience remains clear without animation.
- Tune motion for perceived speed. Use ease-out curves instead of ease-in for feedback to user input, so the change
  starts at full speed and settles. Keep most interface animations under 300 ms. When an interaction must feel snappy,
  use a custom `cubic-bezier()` curve instead of the browser's `ease` keyword. Make loading spinners rotate quickly. A
  slow spinner makes the same wait feel longer.
- Prevent overlap, clipping, unreadable wrapping, and layout shift at every width in scope. By default, the scope is one
  desktop width. When the user requests responsive behavior, build responsive constraints from content rather than
  device labels, and include narrow and wide widths.
- For images, choose responsive crops and delivery sizes that preserve the focal point without unnecessary download
  weight. Give meaningful images useful alt text and decorative images empty alt text.
- Preserve semantic structure, keyboard operation, visible focus, adequate contrast, and target sizes. Match the
  project's accessibility standard when it is stricter.
- Keep selector specificity and component ownership predictable. Do not rely on competing selectors or fragile cascade
  order to establish spacing and state.

#### Select visual cues

Use the brief, content, required text, and display constraints to
[choose the form](references/visual-cues.md#choose-the-form) for each item. Apply the text test in step 3. Preserve
required text and use one cue for one meaning. Return each item's cue, remaining visible text, and accessible
equivalent. When another workflow requests only cue selection, leave implementation, rendering, and delivery to the
caller.

### 5. Render, inspect, and revise

Run repository-required checks and the narrowest additional checks that prove the changed behavior. Select among
formatting, lint, typecheck, tests, and build according to the affected surface. Reuse passing evidence until edits or
unresolved concerns invalidate it. Then do rendered verification with the chromium-browser skill when it is available in
this session. Otherwise, use the host's DevTools/browser tool. Do not fall back to Computer Use or ad-hoc Playwright
scripts while a DevTools browser tool is available.

Scale the inspection matrix to the change. Repository instructions may reduce the viewport/state matrix, including
waiving multi-viewport checks. Follow those instructions. Absent such instructions, a small edit to existing UI needs
verification only of the changed states at one representative viewport. A new or substantially redesigned surface needs
one desktop viewport in its single theme and every changed interaction and state. When the user requests responsive
behavior or several themes, add representative narrow and wide viewports and each requested theme. Behavior belongs in
the repository's automated tests where they exist. Use the browser for visual, layout, and theme questions.

Run the [Rendered visual audit](#rendered-visual-audit) on this inspection matrix. Fix visible defects. Replace or
remove text that fails the audit. Remove elements that serve neither the brief nor the art direction. Repeat the
affected checks after edits.

Do not claim visual verification from source inspection alone when rendering is available. If the environment cannot
render the UI, state that limitation and report exactly what was verified instead.

#### Rendered visual audit

For an existing render, accept the task-owned tab, brief, viewport, themes, states, and required content. When another
workflow requests only this audit, leave edits, tab management, and delivery to the caller.

Check the rendered result for content hierarchy, group boundaries, subject specificity, asset loading, overflow,
overlap, truncation, contrast, focus, hover, motion, empty/error states, and theme variants in scope. Confirm that each
item's group and each group's extent remain obvious at the tested widths and in each theme. Compare the result with the
brief and the art direction.

At normal zoom, compare the page title, a section heading, and its first item in context. Can you distinguish the levels
and tell which items belong together without reading the words? If levels blur or reverse, compare rendered font sizes,
weights, line heights, and gaps. Adjust the shared styles and recheck adjacent sections and affected views.

Use the criteria in [Audit the render](references/visual-cues.md#audit-the-render) and the text test in step 3. Preserve
the caller's required content. Identify each line to replace or remove. After revision, confirm that each cue remains
understandable without the text that it replaced.

Return the inspected viewports, themes, and states, observed defects, proposed corrections, and any unverified checks.
Only report a pass when rendered evidence covers the requested scope and no defects remain.

## Completion

Completion requires the requested artifact or code, a subject-specific direction reflected in the implementation,
passing relevant local checks, and rendered inspection evidence when tooling permits. Report the direction in one
sentence, the checks and viewports exercised, and any remaining limitation. When you converted or removed existing text,
name it so that the user can restore it.

Finish builds with `### ✨ Built: <surface>`, `🎨 Direction — <one sentence>`, and `### 🧪 Verification`. When several
states were inspected, use a compact viewport/state/result table. When screenshots or artifacts are available, link
them. Add `### ⚠️ Remaining` only when non-empty. Agent-report decoration does not authorize emoji or ASCII ornament in
shipped interface copy, snapshots, or source unless the brief or design system calls for it.
