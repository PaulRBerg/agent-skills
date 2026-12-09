# Visual Cues

Give each piece of information a visual form before you write a sentence for it. Reading costs the user more effort than
recognition. Use text for what only words can carry.

## Choose the form

Classify what each part of the content tells the user. Then choose its form from this table.

| The content tells the user         | Show it with                                                            | Text that stays                                  |
| ---------------------------------- | ----------------------------------------------------------------------- | ------------------------------------------------ |
| A state, such as healthy or failed | An icon with color and shape, a status dot, or a change to the object   | A short state name when the state is unfamiliar  |
| An activity in progress            | A spinner, a progress bar or ring, a skeleton, or motion on the item    | A measured value, such as `3 of 12`              |
| Nothing is wrong or new            | No element, or one quiet mark                                           | None                                             |
| An empty collection                | An illustration or an icon, with the action that adds the first item    | The action label                                 |
| A quantity, comparison, or trend   | A bar, a meter, a sparkline, a chart, or relative size                  | The number and its unit                          |
| A count of people or objects       | A pictogram                                                             | The number                                       |
| A category, type, or source        | An icon, a color, a shape, a logo, or an avatar                         | The name, when the user must read or copy it     |
| A sequence, schedule, or process   | A stepper, a timeline, or a flow diagram                                | Short step names and dates                       |
| A relation or structure            | A diagram, connecting lines, indentation, or grouping                   | Node names                                       |
| A physical or spatial instruction  | An illustration of the correct result and of the common mistake         | One short caption for each picture               |
| An element is interactive          | The cursor, hover and pressed states, a chevron, a handle, or elevation | None                                             |
| A secondary detail                 | A tooltip, a popover, or a disclosure that opens on demand              | The detail, inside that element                  |
| A concept or an explanation        | An annotated diagram, or a worked example with live values              | Diagram labels, then at most one short paragraph |

## Text that stays

Keep visible text when it is one of these:

- A name, a value, or a unit.
- An action label.
- An error message that tells the user what happened and how to recover.
- Text that a legal, safety, or accessibility requirement demands.
- Content that the user supplied, or content that the user asked for as text.

For any other string, name what the user loses without it. If you cannot name the loss, remove the string.

## Text to replace or remove

Question these defaults first. Each row gives the form that usually replaces the text.

| Text default                                                         | Replacement                                                            |
| -------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| A sentence that reports a running job                                | A progress bar across the affected region and a spinner in the control |
| "No issues found" or another all-clear line                          | Nothing. Show an element only when there is an issue                   |
| A subtitle below every row that repeats its category                 | A group heading, an icon, or a color. Otherwise, no subtitle           |
| A long qualifier inside a table cell                                 | The value, a small icon, and a tooltip with the full wording           |
| Three sentences that each state one scenario result                  | One bar chart on a shared scale                                        |
| A sentence that gives a group size and its traits                    | A pictogram and icon chips                                             |
| A paragraph that gives phases and dates                              | A proportional timeline                                                |
| Services or features as pairs of heading and paragraph               | Cards with one icon each, and one illustration that connects the parts |
| A note about data processing, provenance, or method in the main flow | A settings page, an about page, or a disclosure                        |
| A slogan, an eyebrow, or a helper paragraph below a heading          | Nothing. The heading and the content do the work                       |
| "Click to expand" or another instruction for a familiar control      | The affordance of the control                                          |
| A legend that names each series                                      | A direct label on each mark                                            |

## Make each cue readable

- Use one cue for one meaning across the surface.
- Use the conventional icon for a familiar concept. Take icons from the project's icon library. Do not use emoji as
  icons unless the design system does.
- Pair color with a shape or an icon. Color alone does not carry meaning for every user.
- Match the size of the cue to the importance of the state. A state that affects the whole page needs a page-level cue.
- When a cue replaces visible text, keep that text for assistive technology. Use an accessible name, visually hidden
  text, or a live region for state changes.
- Give an unfamiliar cue a tooltip that holds the full wording.
- Do not let decoration look like data. Follow [SVG design](svg-design.md) for decorative motifs.

## Icons and artwork

- Give repeated items an icon: navigation entries, cards, list rows, stat tiles, settings, and primary actions.
- Give the surface at least one subject-specific graphic. Prefer a graphic that shows the content to a motif that only
  fills space.
- Convert prose before you decorate. Artwork beside unchanged prose does not reduce the text.
- A request for a simple or basic page limits the number of elements. It does not ask for a text-only page.

## Respond to feedback about text

- When the user asks for less text, convert sentences into cues or remove them. New styles around the same words do not
  satisfy the request.
- When the user asks for more explanation, add a diagram, a worked example, or an annotated illustration before you add
  paragraphs.
- When you add content, keep the existing artwork and cues. If space is short, add a section or a page.
- When the user removes one string, check the same surface for strings of the same kind. Give them the same treatment
  and report it.

## Audit the render

1. In the rendered surface, list every sentence, subtitle, caption, helper line, and legend.
2. Test each one against [Text that stays](#text-that-stays). Replace or remove each one that fails.
3. Look at the surface without reading it. Check that state, hierarchy, and the next action are still clear.
4. Check each cue for its meaning on hover or focus, its accessible name, and its contrast.
5. Render the surface again after the changes.
