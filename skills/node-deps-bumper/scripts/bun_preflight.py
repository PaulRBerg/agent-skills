"""Apply Bun's effective release-age policy to a temporary dependency graph."""

import json
import os
import shutil
import subprocess
import tempfile
import tomllib
from pathlib import Path


def policy_for(root: Path) -> tuple[int, list[str]]:
    if not any((root / name).is_file() for name in ("bun.lock", "bun.lockb")):
        return 0, []
    global_root = os.environ.get("XDG_CONFIG_HOME") or os.environ.get("HOME")
    configs = [Path(global_root) / ".bunfig.toml"] if global_root else []
    configs.append(root / "bunfig.toml")
    policy = {}
    for config in configs:
        try:
            with config.open("rb") as source:
                install = tomllib.load(source).get("install", {})
        except FileNotFoundError:
            continue
        except OSError, ValueError:
            # Configs can contain registry credentials; do not echo parser input.
            raise ValueError(f"cannot read Bun configuration: {config}") from None
        if not isinstance(install, dict):
            raise TypeError(f"expected an install table in {config}")
        policy.update(install)

    age = policy.get("minimumReleaseAge", 0)
    excludes = policy.get("minimumReleaseAgeExcludes", [])
    if type(age) is not int or age < 0:
        raise ValueError("minimumReleaseAge must be a nonnegative integer")
    if not isinstance(excludes, list) or any(
        not isinstance(name, str) or not name or any(c in name for c in ",\r\n") for name in excludes
    ):
        raise ValueError("minimumReleaseAgeExcludes must be an array of package names")
    return age, excludes


def manifests(root: Path) -> dict[Path, dict]:
    manifest = Path("package.json")
    documents = {manifest: json.loads((root / manifest).read_text())}
    workspaces = documents[manifest].get("workspaces", [])
    patterns = workspaces.get("packages", []) if isinstance(workspaces, dict) else workspaces
    for pattern in patterns:
        if pattern.startswith("!"):
            continue
        if Path(pattern).is_absolute() or ".." in Path(pattern).parts or "{" in pattern:
            raise ValueError(f"unsupported Bun workspace pattern for preflight: {pattern}")
        for member in root.glob(f"{pattern}/package.json"):
            relative = member.relative_to(root)
            if "node_modules" not in relative.parts and ".git" not in relative.parts:
                documents[relative] = json.loads(member.read_text())
    return documents


def resolve(root: Path, documents: dict[Path, dict]) -> str | None:
    with tempfile.TemporaryDirectory(prefix="bun-preflight-") as directory:
        stage = Path(directory)
        for relative, document in documents.items():
            dest = stage / relative
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_text(json.dumps(document))
        patches = documents[Path("package.json")].get("patchedDependencies", {}).values()
        for name in ("bun.lock", "bun.lockb", "bunfig.toml", ".npmrc", *patches):
            source = root / name
            if Path(name).is_absolute() or ".." in Path(name).parts:
                raise ValueError("Bun preflight requires project-relative patch paths")
            if source.is_file():
                (stage / name).parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(source, stage / name)
        result = subprocess.run(
            ["bun", "install", "--dry-run", "--ignore-scripts"],
            cwd=stage,
            capture_output=True,
            text=True,
            check=False,
        )
        if result.returncode:
            for line in result.stderr.splitlines():
                if "minimum-release-age" in line:
                    return line.strip()
            raise ValueError(
                f"Bun preflight failed (exit {result.returncode}). Check registry access and local dependencies."
            )
        return None


def dependency_maps(documents: dict[Path, dict], catalogs: bool):
    for document in documents.values():
        for key in ("dependencies", "devDependencies", "optionalDependencies"):
            yield document.get(key, {})
    if catalogs:
        root = documents[Path("package.json")]
        for container in (root, root.get("workspaces")):
            if isinstance(container, dict):
                yield container.get("catalog", {})
                yield from container.get("catalogs", {}).values()


def check_updates(root: Path, entries: list[dict], *, preview: bool) -> None:
    if not entries or not policy_for(root)[0]:
        return
    documents = manifests(root)
    candidates = []
    for row in entries:
        name, current = row["package"], row["current"]
        if row.get("action") in ("skip-fixed", "skip-age"):
            if not preview:
                raise ValueError(f"cannot apply held update for {name}")
            continue
        matches = [deps for deps in dependency_maps(documents, preview) if deps.get(name) == current]
        if not matches:
            if not preview:
                raise ValueError(f"no matching direct dependency for {name} at {current}")
            # Taze can display an npm alias or a fixed packageManager as a range.
            row.update(action="review", reason="No matching dependency range in Bun manifests")
            continue
        candidates.append((row, matches))

    def probe(batch):
        for row, matches in batch:
            for deps in matches:
                deps[row["package"]] = row["available"]
        error = resolve(root, documents)
        for row, matches in batch:
            for deps in matches:
                deps[row["package"]] = row["current"]
        return error

    if not candidates or not (error := probe(candidates)):
        return
    if not preview:
        raise ValueError(error)
    # Isolate affected upgrades only when the combined resolution fails.
    if baseline := resolve(root, documents):
        raise ValueError(f"existing Bun graph is age-blocked: {baseline}")

    def isolate(batch, reason):
        if len(batch) == 1:
            batch[0][0].update(action="skip-age", reason=reason)
            return
        middle = len(batch) // 2
        for half in (batch[:middle], batch[middle:]):
            if blocked := probe(half):
                isolate(half, blocked)

    isolate(candidates, error)
    allowed = [item for item in candidates if item[0]["action"] != "skip-age"]
    if allowed and (combined := probe(allowed)):
        raise ValueError(f"combined Bun graph is age-blocked: {combined}")
