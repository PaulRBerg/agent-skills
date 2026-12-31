"""Plan bounded updates to observed Codex Desktop project settings."""

import json
import os
import shutil
import sqlite3
import tempfile
from contextlib import closing, contextmanager, nullcontext
from dataclasses import dataclass
from pathlib import Path

EXPANDED = "sidebar-project-expanded-v1-codex:"
IMPORT = "external-agent-import-discovery:claude-code"
ROOTS = {"active-workspace-roots", "electron-saved-workspace-roots"}


class DesktopError(RuntimeError):
    rollback_failed = False


@dataclass(frozen=True)
class Relocation:
    old: str
    new: str

    def path(self, value):
        if isinstance(value, str) and (value == self.old or value.startswith(self.old + "/")):
            return self.new + value[len(self.old) :]
        return value

    def roots(self, values, existing: set[str]) -> int:
        if not isinstance(values, list):
            return 0
        count = 0
        for index, value in enumerate(values):
            moved = self.path(value)
            if moved != value:
                if moved in existing:
                    raise DesktopError(f"Codex Desktop already contains {moved}")
                values[index] = moved
                count += 1
        return count

    def setting(self, key: str, value) -> int:
        if key.startswith("electron-owner-value:"):
            key = key.split(":", 2)[1]
        if key in ROOTS and isinstance(value, list):
            return self.roots(value, {item for item in value if isinstance(item, str)})
        if not isinstance(value, dict):
            return 0
        if key == "local-projects":
            projects = [
                project
                for project in value.values()
                if isinstance(project, dict) and isinstance(project.get("rootPaths"), list)
            ]
            existing = {item for project in projects for item in project["rootPaths"] if isinstance(item, str)}
            old_name, new_name = Path(self.old).name, Path(self.new).name
            count = 0
            for project in projects:
                paths = project["rootPaths"]
                if paths == [self.old] and old_name != new_name and project.get("name") == old_name:
                    project["name"] = new_name
                    count += 1
                count += self.roots(paths, existing)
            return count
        if key == "sidebar-collapsed-groups":
            return self.keys(value, "")
        if key == IMPORT or key.startswith(IMPORT + ","):
            count = 0
            for item in (value.get("result") or {}).get("items") or []:
                for session in (item.get("details") or {}).get("sessions") or []:
                    cwd = session.get("cwd")
                    moved = self.path(cwd)
                    if moved != cwd:
                        session["cwd"] = moved
                        count += 1
            return count
        return 0

    def keys(self, settings: dict, prefix: str) -> int:
        count = 0
        for key in list(settings):
            if key.startswith(prefix):
                moved = prefix + self.path(key[len(prefix) :])
                if moved != key:
                    if moved in settings:
                        raise DesktopError(f"Codex Desktop key collision at {moved}")
                    settings[moved] = settings.pop(key)
                    count += 1
        return count

    def legacy(self, settings: dict) -> int:
        count = self.keys(settings, EXPANDED)
        for key, value in settings.items():
            if key.startswith("electron-owner-atoms:") and isinstance(value, dict):
                count += self.legacy(value)
            else:
                count += self.setting(key, value)
        return count

    def changes(self, db: sqlite3.Connection) -> dict:
        changes = {}
        for scope, key, raw in db.execute("SELECT scope, key, value FROM settings"):
            if scope == "global":
                if key not in ROOTS | {"local-projects"} and not any(
                    key.startswith(f"electron-owner-value:{name}:") for name in ROOTS
                ):
                    continue
            elif scope.startswith("electron-owner-atoms:"):
                if key not in {"sidebar-collapsed-groups", IMPORT} and not key.startswith((EXPANDED, IMPORT + ",")):
                    continue
            else:
                continue
            moved = key
            if key.startswith(EXPANDED):
                moved = EXPANDED + self.path(key[len(EXPANDED) :])
                if moved == key:
                    continue
                if db.execute("SELECT 1 FROM settings WHERE scope=? AND key=?", (scope, moved)).fetchone():
                    raise DesktopError(f"Codex Desktop key collision at {moved}")
                replacement, count = raw, 1
            else:
                value = json.loads(raw)
                count = self.setting(key, value)
                if not count:
                    continue
                replacement = json.dumps(value, ensure_ascii=False, separators=(",", ":"))
            changes[scope, key] = (raw, moved, replacement, count)
        return changes


def regular(path: Path) -> bool:
    return not path.parent.is_symlink() and path.is_file(follow_symlinks=False)


def replace_checked(path: Path, expected: bytes, updated: bytes) -> None:
    fd, name = tempfile.mkstemp(dir=path.parent)
    temp = Path(name)
    try:
        with os.fdopen(fd, "wb") as stream:
            stream.write(updated)
        shutil.copymode(path, temp, follow_symlinks=False)
        if not regular(path) or path.read_bytes() != expected:
            raise DesktopError(f"Codex Desktop settings changed: {path}")
        os.replace(temp, path)
    finally:
        temp.unlink(missing_ok=True)


@dataclass
class DesktopPlan:
    move: Relocation
    database: Path
    rows: dict
    legacy: Path
    original: bytes
    updated: bytes
    count: int

    def summary(self) -> list[dict]:
        result = []
        if self.rows:
            result.append({"path": str(self.database), "occurrences": sum(row[-1] for row in self.rows.values())})
        if self.count:
            result.append({"path": str(self.legacy), "occurrences": self.count})
        return result

    @contextmanager
    def transaction(self):
        yield
        written = False
        try:
            with closing(self.connect()) if self.rows else nullcontext() as db:
                if db is not None:
                    db.execute("BEGIN IMMEDIATE")
                    if self.move.changes(db) != self.rows:
                        raise DesktopError(f"Codex Desktop settings changed: {self.database}")
                    for (scope, key), (_, moved, value, _) in self.rows.items():
                        db.execute(
                            "UPDATE settings SET key=?, value=? WHERE scope=? AND key=?", (moved, value, scope, key)
                        )
                if self.count:
                    replace_checked(self.legacy, self.original, self.updated)
                    written = True
                if db is not None:
                    db.commit()
        except (OSError, sqlite3.Error, DesktopError, ValueError, TypeError, AttributeError) as error:
            if written:
                try:
                    replace_checked(self.legacy, self.updated, self.original)
                except (OSError, DesktopError) as failure:
                    issue = DesktopError(f"{error}; Codex Desktop rollback failed: {failure}")
                    issue.rollback_failed = True
                    raise issue from failure
            raise DesktopError(f"Cannot update Codex Desktop settings: {error}") from error

    def connect(self):
        if not regular(self.database):
            raise DesktopError(f"Codex Desktop database unavailable: {self.database}")
        return sqlite3.connect(self.database.as_uri() + "?mode=rw", uri=True, timeout=1)


def plan_desktop(codex_home: Path, old_root: Path, new_root: Path) -> DesktopPlan:
    move = Relocation(str(old_root), str(new_root))
    database = codex_home / ".codex-global-state.sqlite"
    legacy = codex_home / ".codex-global-state.json"
    rows = {}
    original = updated = b""
    count = 0
    try:
        if regular(database):
            with closing(sqlite3.connect(database.as_uri() + "?mode=ro", uri=True, timeout=1)) as db:
                rows = move.changes(db)
        if regular(legacy):
            original = legacy.read_bytes()
            settings = json.loads(original)
            count = move.legacy(settings)
            if count:
                updated = json.dumps(settings, ensure_ascii=False, separators=(",", ":")).encode()
    except (OSError, sqlite3.Error, ValueError, TypeError, AttributeError) as error:
        raise DesktopError(f"Cannot inspect Codex Desktop settings: {error}") from error
    return DesktopPlan(move, database, rows, legacy, original, updated, count)
