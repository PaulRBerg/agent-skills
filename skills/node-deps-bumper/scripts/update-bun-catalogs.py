#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.14"
# dependencies = []
# ///
"""Preview or atomically apply selected Taze updates to Bun catalogs."""

import argparse
import json
import os
import re
import sys
import tempfile
from pathlib import Path
from typing import Any

from bun_preflight import manifests, policy_for, resolve

VERSION_RE = re.compile(r"^(?P<prefix>\^|~)?(?P<version>\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?)$")


class CatalogError(ValueError):
    pass


def parse_version(value: Any, context: str) -> tuple[str, str]:
    if not isinstance(value, str) or not (match := VERSION_RE.fullmatch(value)):
        raise CatalogError(f"unsupported version in {context}: {value!r}")
    return match.group("prefix") or "", match.group("version")


def selected_names(values: list[str]) -> list[str]:
    names: list[str] = []
    for value in values:
        names.extend(item.strip() for item in value.split(",") if item.strip())
    if not names:
        raise CatalogError("--include must select at least one package")
    return list(dict.fromkeys(names))


def plan_updates(plan: dict[str, Any], names: list[str]) -> dict[str, list[dict[str, Any]]]:
    updates = plan.get("updates")
    if not isinstance(updates, list):
        raise CatalogError("plan updates must be an array")
    selected: dict[str, list[dict[str, Any]]] = {}
    for name in names:
        matches = [entry for entry in updates if isinstance(entry, dict) and entry.get("package") == name]
        if not matches:
            raise CatalogError(f"selected package is missing from plan: {name}")
        selected[name] = matches
    return selected


def catalog_maps(document: dict[str, Any]) -> list[tuple[str, dict[str, Any]]]:
    workspaces = document.get("workspaces")
    if isinstance(workspaces, dict) and ("catalog" in workspaces or "catalogs" in workspaces):
        location = workspaces
        label = "workspaces."
    elif "catalog" in document or "catalogs" in document:
        location = document
        label = ""
    else:
        raise CatalogError("package.json has no Bun catalog configuration")
    maps: list[tuple[str, dict[str, Any]]] = []
    default = location.get("catalog")
    if default is not None:
        if not isinstance(default, dict):
            raise CatalogError(f"{label}catalog must be an object")
        maps.append(("default", default))
    named = location.get("catalogs")
    if named is not None:
        if not isinstance(named, dict):
            raise CatalogError(f"{label}catalogs must be an object")
        for catalog_name, catalog in sorted(named.items()):
            if not isinstance(catalog, dict):
                raise CatalogError(f"{label}catalogs.{catalog_name} must be an object")
            maps.append((catalog_name, catalog))
    return maps


def accepted_targets(package: str, entries: list[dict[str, Any]]) -> dict[str, str]:
    targets: dict[str, str] = {}
    for entry in entries:
        current, available = entry.get("current"), entry.get("available")
        prefix, _ = parse_version(current, f"plan current for {package}")
        target_prefix, _ = parse_version(available, f"plan available for {package}")
        if entry.get("action") in ("skip-fixed", "skip-age") or target_prefix != prefix:
            raise CatalogError(f"invalid accepted range transition for {package}: {current} to {available}")
        if current in targets and targets[current] != available:
            raise CatalogError(f"ambiguous accepted targets for {package}: {current}")
        targets[current] = available
    return targets


def update_document(
    document: dict[str, Any],
    selected: dict[str, list[dict[str, Any]]],
    catalogs: list[str] | None = None,
    *,
    exact: bool = False,
) -> list[dict[str, str]]:
    maps = catalog_maps(document)
    if catalogs is not None:
        unknown = set(catalogs) - {name for name, _ in maps}
        if unknown:
            raise CatalogError(f"unknown Bun catalogs: {', '.join(sorted(unknown))}")
        maps = [(name, catalog) for name, catalog in maps if name in catalogs]
    changes: list[tuple[dict[str, Any], dict[str, str]]] = []
    for package, entries in selected.items():
        occurrences = [(name, catalog) for name, catalog in maps if package in catalog]
        if not occurrences:
            raise CatalogError(f"selected package is missing from selected Bun catalogs: {package}")
        if exact:
            targets = accepted_targets(package, entries)
            matched = set()
            for catalog_name, catalog in occurrences:
                current = catalog[package]
                if isinstance(current, str) and current in targets:
                    change = {"package": package, "catalog": catalog_name, "from": current, "to": targets[current]}
                    changes.append((catalog, change))
                    matched.add(current)
            if missing := targets.keys() - matched:
                raise CatalogError(f"stale plan for {package}: no matching current {', '.join(sorted(missing))}")
            continue
        for catalog_name, catalog in occurrences:
            prefix, current = parse_version(catalog[package], f"catalog {catalog_name} entry for {package}")
            matches = []
            for entry in entries:
                value = entry.get("current")
                if not isinstance(value, str) or not (match := VERSION_RE.fullmatch(value)):
                    continue
                if match.group("version") == current:
                    matches.append(entry)
            if not matches:
                raise CatalogError(
                    f"stale plan for {package} in catalog {catalog_name}: no matching current {catalog[package]}"
                )
            if not prefix and any(entry.get("action") == "skip-fixed" for entry in matches):
                continue
            targets = {parse_version(entry.get("available"), f"plan available for {package}")[1] for entry in matches}
            if len(targets) != 1:
                raise CatalogError(f"ambiguous plan targets for {package} in catalog {catalog_name}")
            plan_prefixes = {parse_version(entry["current"], f"plan current for {package}")[0] for entry in matches}
            if "" not in plan_prefixes and prefix not in plan_prefixes:
                raise CatalogError(f"stale plan prefix for {package} in catalog {catalog_name}")
            replacement = f"{prefix}{targets.pop()}"
            change = {"package": package, "catalog": catalog_name, "from": catalog[package], "to": replacement}
            changes.append((catalog, change))
    # Validate every occurrence before changing the in-memory document or writing it.
    for catalog, change in changes:
        catalog[change["package"]] = change["to"]
    return [change for _, change in changes]


def atomic_write(path: Path, document: dict[str, Any]) -> None:
    encoded = (json.dumps(document, indent=2, ensure_ascii=False) + "\n").encode()
    descriptor, temporary_name = tempfile.mkstemp(prefix=f".{path.name}.", dir=path.parent)
    temporary = Path(temporary_name)
    try:
        with os.fdopen(descriptor, "wb") as handle:
            handle.write(encoded)
            handle.flush()
            os.fsync(handle.fileno())
        os.chmod(temporary, path.stat().st_mode)
        os.replace(temporary, path)
    finally:
        if temporary.exists():
            temporary.unlink()


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", required=True, type=Path)
    plans = parser.add_mutually_exclusive_group(required=True)
    plans.add_argument("--plan", type=Path, help="plan with legacy version matching")
    plans.add_argument("--accepted-plan", type=Path, help="selected transitions with exact range matching")
    parser.add_argument("--include", required=True, action="append")
    parser.add_argument("--catalog", action="append", help="catalog to update (repeatable; default selects all)")
    parser.add_argument("--write", action="store_true")
    args = parser.parse_args()
    package_path = args.root if args.root.name == "package.json" else args.root / "package.json"
    try:
        names = selected_names(args.include)
        document = json.loads(package_path.read_text(encoding="utf-8"))
        plan = json.loads((args.accepted_plan or args.plan).read_text(encoding="utf-8"))
        changes = update_document(
            document, plan_updates(plan, names), args.catalog, exact=args.accepted_plan is not None
        )
        root = package_path.parent.resolve()
        if changes and policy_for(root)[0]:
            documents = manifests(root)
            documents[Path("package.json")] = document
            if reason := resolve(root, documents):
                raise CatalogError(reason)
        if args.write:
            atomic_write(package_path, document)
    except (OSError, TypeError, ValueError) as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 64
    print(
        json.dumps({"schemaVersion": 1, "wrote": args.write, "file": str(package_path), "changes": changes}, indent=2)
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
