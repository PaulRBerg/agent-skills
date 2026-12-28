# Effect Atom

Effect Atom separates core atoms from framework bindings. The `@effect-atom/*` packages are v3-only. Do not mix them
with Effect 4. Verify APIs against the installed packages:

- core `Atom`, `AsyncResult`, `AtomRegistry`, `AtomRef`, `AtomRpc`, `AtomHttpApi`, and `Hydration`: `effect/reactivity`
  (`@stability unstable`).
- React hooks, `RegistryProvider`, and `HydrationBoundary`: `@effect/atom-react` (also `@effect/atom-solid`,
  `@effect/atom-vue`), at the same version as `effect`.

```ts
import { AsyncResult, Atom } from "effect/reactivity";
import { RegistryProvider, useAtomSet, useAtomValue } from "@effect/atom-react";
```

## Atom Semantics

- `Atom.make(value)` creates writable state. `Atom.make(get => value)` creates derived state.
- An Effect or Stream passed to `Atom.make` produces an `AsyncResult` (v3 `Result`), not the raw success value.
- From 4.1.6, a Stream atom that completes without emitting fails with `Cause.NoSuchElementError` and keeps
  `previousSuccess`. Handle that failure when an empty run is a valid state.
- Use `Atom.family` for stable parameterized atoms and `Atom.keepAlive` only when state must outlive component mounts.
- When atoms need an Effect runtime with services, use `Atom.runtime(layer)`. Its `atom`, `fn`, and `pull` accept
  Effects requiring those services.
- `Atom.fn` creates a writable Effect/Stream function. Its handler receives the written argument and an `FnContext`.
- Use `get.addFinalizer` or a scoped Effect for listeners and resources owned by an atom.
- From 4.2.2, unobserved lazy atoms stay stale after `Atom.batch` and recompute on the next read. If an
  `Atom.withEquality` equality function throws, the next read retries.

## React Boundaries

Use `useAtomValue` to read and `useAtomSet` to write. For `AsyncResult`-backed mutation atoms, select
`mode: "promiseExit"` when the caller must branch on typed success or failure. Do not discard the `Exit` merely to mimic
an untyped async callback.

Render `AsyncResult` states explicitly (`AsyncResult.match` or `AsyncResult.builder`), including initial/waiting and
failure. Use `useAtomSuspense` only when the surrounding React boundary is designed to suspend or surface failures.

Inspect `AtomRpc`, `AtomHttpApi`, and hydration modules only when the task uses them. For ordinary state work, do not
load their APIs.

From 4.2.1, `AtomRegistry.has` checks for a staged or initialized value by atom or serialization key without evaluation.
In an `Atom.withServerValue` callback, use `get.registry.has(self)` to check availability before reading.
