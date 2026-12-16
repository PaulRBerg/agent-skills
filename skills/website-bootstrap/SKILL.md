---
argument-hint: "[folder] [vite|next]"
compatibility: Requires both local template repositories, Git, tar, Bun, Ni, and Just.
disable-model-invocation: true
name: website-bootstrap
skill-dependencies:
  - node-deps-bumper
description:
  Bootstrap a Vite or Next.js website in the current or specified folder. Update both local templates first, including
  major versions.
---

# Website Bootstrap

Follow the user's instructions over these defaults. Capture the initial working directory before entering either
template repository. Use that directory as the destination unless the user specifies a folder. Resolve relative paths
from that same directory. Default to Vite. Treat a lone `next` or `vite` as the template selector. Use `./next` or
`./vite` for a folder with that name.

| Template         | Repository                       |
| ---------------- | -------------------------------- |
| `vite` (Vite)    | `~/work/templates/vite-template` |
| `next` (Next.js) | `~/work/templates/next-template` |

1. Before making changes, verify that the destination is outside both template repositories. Accept a missing folder or
   one that is empty except for optional `.git` metadata. If the destination fails either check, ask for another folder.
   Never overwrite existing files.
2. On every run, invoke `$node-deps-bumper` with both repository paths above. Follow its multi-repository workflow.
   Invoking this skill authorizes all eligible major upgrades in both templates. Review each exact `review-major`
   transition. Include it in the accepted plan without asking again. Respect pins, holds, and release-age policies.
3. Complete all required migrations. Fix every regression caused by the updates and verify both templates. If either
   update remains blocked, report the blocker and leave the destination untouched. If both templates are already
   current, continue with website creation.
4. Recheck the destination and create it if necessary. Export the selected template's verified commit with
   `git archive`. Include tracked dotfiles and `bun.lock`. Exclude `.env`, `.env.*`, and any credentials. Extract the
   archive into the destination with `tar`.
5. In the copy, derive a valid package name from the folder name. Set it in `package.json` and the root workspace entry
   in `bun.lock`. For Vite, rename the Vitest project and the theme storage key in the implementation and tests. For
   Next.js, update `project_name` in `.serena/project.yml`.

## Verification

In the destination, run `ni --frozen-lockfile` and `just full-check`. For Next.js, also run `just build`. Fix any setup
failures and rerun affected checks.

Report the destination, template, updates to both repositories, and verification results. Include the local start
command `just dev`.
