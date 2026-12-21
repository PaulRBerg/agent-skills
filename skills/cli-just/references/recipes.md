# Just Recipes Reference

> Read for recipe shape, dependencies, parameters, attributes, or command echoing. Discover version-sensitive syntax
> from the installed `just --help`, `just --man`, or current manual before writing it.

Keep recipes explicit and short. Use parameters and dependencies only when they make the invocation clearer. If a helper
is not an intended entrypoint, make it private. Scope environment variables, working directories, OS restrictions,
confirmations, grouping, and parallelism to the recipe that needs them.

## Native executable checks

Use Just-native checks instead of shell `command -v` or backtick `which`. When the justfile already enables the needed
`set unstable` and `set lists`, `which()` with `assert()` can give an actionable install message. Otherwise use
`require()` when its standard missing-executable error is enough. If every recipe needs the tool, put the assertion at
top level. Otherwise, put it in a private prerequisite of affected recipes.

## Cached recipes

`[cache]` is unstable and applies only to `[script]` recipes. Use it only when the cache key captures every input that
matters. By default, the key includes variables that the justfile exports or unexports, but not inherited environment
variables. Since 1.59.0, `[cache(environment = EXPRESSION)]` adds variables to the key or removes them from it. List
literals need `set lists`. Keep `.justcache` out of version control. Use `--no-cache` to bypass the cache and
`--clean [RECIPE_PATH]` to clear it. From 1.60.0, the cache also invalidates when declared outputs change.

## Quiet recipes and command prefixes

In a quiet linewise recipe (`@recipe:`), use a line-level `@` only to echo that command. In a linewise recipe with an
unprefixed header, a line-level `@` suppresses echo for one command. `-` ignores one command error. A header-level `@`
prints the body of a shebang or `[script]` recipe. See [inline-scripts.md](inline-scripts.md).

```just
@check:
    cargo test
    @echo "this command is deliberately echoed"
```
