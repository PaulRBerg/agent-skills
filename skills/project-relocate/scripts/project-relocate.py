#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.14"
# dependencies = []
# ///
"""Preview and apply a project rename or local move."""

import argparse
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
from compression import zstd
from dataclasses import dataclass
from pathlib import Path
from uuid import UUID

from codex_desktop import DesktopError, plan_desktop

EXCLUDED_PARTS = {
    ".git",
    ".hg",
    ".svn",
    ".mypy_cache",
    ".pytest_cache",
    ".ruff_cache",
    "target",
    "node_modules",
    ".venv",
    "venv",
    ".cache",
    "__pycache__",
    "dist",
    "build",
    ".next",
    "coverage",
}
PROTECTED_FILES = {"PROMPT.md", "TODO.md"}
MAX_CODEX_HEADER_BYTES = 4 * 1024 * 1024


class RenameError(RuntimeError):
    pass


@dataclass(frozen=True)
class Replacement:
    path: Path
    pairs: tuple[tuple[bytes | re.Pattern[bytes], bytes], ...]
    occurrences: int


def claude_project_name(project: Path) -> str:
    # Claude Code sanitizes and hashes JavaScript strings one UTF-16 code unit at a time.
    data = str(project).encode("utf-16-le", "surrogatepass")
    units = [unit for (unit,) in struct.iter_unpack("<H", data)]
    name = re.sub(r"[^A-Za-z0-9]", "-", "".join(map(chr, units)))
    if len(name) <= 200:
        return name

    value = 0
    for unit in units:
        value = (31 * value + unit) & 0xFFFFFFFF
    if value >= 2**31:
        value = 2**32 - value  # Absolute value of the signed 32-bit hash.
    suffix = ""
    while value:
        value, digit = divmod(value, 36)
        suffix = "0123456789abcdefghijklmnopqrstuvwxyz"[digit] + suffix
    return f"{name[:200]}-{suffix or '0'}"


def pinned_claude_project() -> str | None:
    name = os.environ.get("CLAUDE_CODE_PROJECT_DIR_NAME", "")
    if not os.environ.get("CLAUDE_CONFIG_DIR") or not re.fullmatch(r"[A-Za-z0-9_-]{1,64}", name):
        return None
    if re.fullmatch(r"CON|PRN|AUX|NUL|COM[0-9]|LPT[0-9]", name.upper()):
        return None
    return name


def claude_transcript_owner(path: Path, root: Path, cwd_matches: dict[str, bool]) -> str:
    """Only top-level cwd fields establish ownership. Treat conflicting evidence as foreign."""
    owner = "unknown"
    try:
        with path.open("rb") as stream:
            remaining = 4 * 1024 * 1024
            for _ in range(100):
                line = stream.readline(remaining)
                if not line:
                    break
                remaining -= len(line)
                try:
                    record = json.loads(line)
                except ValueError, RecursionError:
                    continue
                cwd = record.get("cwd") if isinstance(record, dict) else None
                if not isinstance(cwd, str) or not cwd:
                    continue
                if cwd not in cwd_matches:
                    directory = Path(cwd)
                    cwd_matches[cwd] = directory.is_relative_to(root) and directory.resolve().is_relative_to(root)
                if not cwd_matches[cwd]:
                    return "foreign"
                owner = "matching"
    except OSError, ValueError:
        return "unknown"
    return owner


def claude_store_owners(project: Path, root: Path, *, pinned: bool) -> set[str]:
    owners = set()
    cwd_matches = {}
    for path in project.glob("*.jsonl"):
        if path.is_symlink() or not path.is_file():
            continue
        owners.add(claude_transcript_owner(path, root, cwd_matches))
        if "matching" in owners and (pinned or "foreign" in owners):
            break
    return owners


def run(*args: str, cwd: Path | None = None) -> str:
    result = subprocess.run(args, cwd=cwd, check=False, text=True, capture_output=True)
    if result.returncode:
        detail = result.stderr.strip() or result.stdout.strip() or f"exit {result.returncode}"
        raise RenameError(f"{' '.join(args)}: {detail}")
    return result.stdout.strip()


def readable_files(
    root: Path, *, project: bool = False, non_git: bool = False, include_local_state: bool = False
) -> list[Path]:
    protected = set() if include_local_state else PROTECTED_FILES
    excluded = {".git"} if include_local_state else EXCLUDED_PARTS
    if root.is_symlink() or not root.exists() or root.name in protected:
        return []
    if root.is_file():
        return [root]
    if project and not non_git and not include_local_state:
        files = []
        for name in run("git", "ls-files", "-z", cwd=root).split("\0"):
            path = root / name
            if not name or path.name in protected or any(part in excluded for part in Path(name).parts):
                continue
            if not path.is_symlink() and path.is_file():
                files.append(path)
        return files
    files: list[Path] = []
    for directory, names, filenames in os.walk(root):
        parent = Path(directory)
        names[:] = [name for name in names if not (parent / name).is_symlink() and not (project and name in excluded)]
        for name in filenames:
            path = parent / name
            if name not in protected and not path.is_symlink() and path.is_file():
                files.append(path)
    return files


def replace_pairs(data: bytes, pairs: tuple[tuple[bytes | re.Pattern[bytes], bytes], ...]) -> tuple[bytes, int]:
    occurrences = 0
    for old, new in pairs:
        if isinstance(old, bytes):
            occurrences += data.count(old)
            data = data.replace(old, new)
        else:

            def replace_name(match: re.Match[bytes], replacement: bytes = new) -> bytes:
                start, end = match.span(1)
                return match[0][: start - match.start()] + replacement + match[0][end - match.start() :]

            data, count = old.subn(replace_name, data)
            occurrences += count
    return data, occurrences


def count_pairs(path: Path, pairs: tuple[tuple[bytes | re.Pattern[bytes], bytes], ...]) -> int:
    try:
        data = path.read_bytes()
    except OSError:
        return 0
    if b"\0" in data:
        return 0
    return replace_pairs(data, pairs)[1]


def prefilter(files: list[Path], roots: list[Path], pairs: tuple[tuple[bytes, bytes], ...]) -> list[Path]:
    """Narrow files to those containing any old needle, using ripgrep when available.

    Returns files unchanged when ripgrep is missing or fails, so the caller's full scan stays authoritative.
    """
    rg = shutil.which("rg")
    searchable = [str(root) for root in roots if root.exists() and not root.is_symlink()]
    if not files or rg is None or not searchable:
        return files
    command: list[str | bytes] = [rg, "--no-config", "-l", "-0", "-F", "-a", "--no-ignore", "--hidden", "-E", "none"]
    for old, _ in pairs:
        command += ["-e", old]
    command += ["--", *searchable]
    try:
        result = subprocess.run(command, check=False, capture_output=True)
    except OSError:
        return files
    if result.returncode not in (0, 1):
        return files
    matched = {os.fsdecode(name) for name in result.stdout.split(b"\0") if name}
    return [path for path in files if str(path) in matched]


def continuity_paths() -> tuple[Path, Path]:
    home = Path.home().resolve()
    return (
        Path(os.environ.get("CLAUDE_CONFIG_DIR") or home / ".claude").expanduser().resolve() / "projects",
        Path(os.environ.get("CODEX_HOME") or home / ".codex").expanduser().resolve(),
    )


def codex_resume_cwds(
    sessions: Path, old_root: Path, new_root: Path, *, renamed_from: Path | None = None
) -> dict[str, list[str]]:
    """Map metadata thread IDs to relocated workspace paths using only active rollout headers."""
    candidates: dict[str, set[str]] = {}
    for path in readable_files(sessions):
        if not path.name.endswith((".jsonl", ".jsonl.zst")):
            continue
        opener = zstd.open if path.suffix == ".zst" else Path.open
        try:
            with opener(path, "rb") as stream:
                # Bound reads even if a damaged rollout lacks the first newline.
                header = json.loads(stream.readline(MAX_CODEX_HEADER_BYTES))
            if not isinstance(header, dict) or header.get("type") != "session_meta":
                continue
            payload = header.get("payload")
            if not isinstance(payload, dict):
                continue
            thread_id, cwd = payload.get("id"), payload.get("cwd")
            if not isinstance(thread_id, str) or not isinstance(cwd, str) or "\0" in cwd:
                continue
            workspace = Path(os.path.normpath(cwd))
            # A preceding rename leaves the original workspace in read-only rollout headers.
            root = renamed_from if renamed_from is not None and workspace.is_relative_to(renamed_from) else old_root
            relative = workspace.relative_to(root)
            candidates.setdefault(str(UUID(thread_id)), set()).add(str(new_root / relative))
        except OSError, EOFError, ValueError, RecursionError, zstd.ZstdError:
            continue
    return {thread_id: sorted(cwds) for thread_id, cwds in candidates.items()}


def is_managed_codex_state(path: Path, codex_home: Path) -> bool:
    if path == codex_home or not path.is_relative_to(codex_home):
        return False
    first_part = path.relative_to(codex_home).parts[0]
    return (
        first_part in {"sessions", "archived_sessions", "history.jsonl", "session_index.jsonl"}
        or first_part == ".codex-global-state.json"
        or re.search(r"\.sqlite3?(?:-|$)", first_part) is not None
    )


def collect_replacements(
    old_root: Path,
    new_root: Path,
    old_name: str,
    new_name: str,
    *,
    continuity_active: bool,
    old_repo: str | None = None,
    include_local_state: bool = False,
    non_git: bool = False,
) -> list[Replacement]:
    claude_projects, codex_home = continuity_paths()
    literal_path_pair = ((str(old_root).encode(), str(new_root).encode()),)
    # Match the repository path or its descendants, never a sibling with the same name prefix.
    path_pattern = re.compile(rb"(" + re.escape(str(old_root).encode()) + rb")(?=$|[/\\\s\"'`<>(){}\[\],;:]|->)")
    path_pair = ((path_pattern, str(new_root).encode()),)
    replacements = []
    codex_config = codex_home / "config.toml"
    if continuity_active:
        claude_roots = [claude_projects, Path.home().resolve() / "claude/projects"]
        roots = [*claude_roots, codex_config]
        candidates = list(
            {path for root in roots for path in readable_files(root) if not is_managed_codex_state(path, codex_home)}
        )
        # A broad search could read rollouts if a custom Codex home overlaps a Claude store.
        if not any(codex_home.is_relative_to(root) or root.is_relative_to(codex_home) for root in claude_roots):
            candidates = prefilter(candidates, roots, literal_path_pair)
        for path in candidates:
            occurrences = count_pairs(path, path_pair)
            if occurrences:
                replacements.append(Replacement(path, path_pair, occurrences))

    repo_pairs: tuple[tuple[bytes | re.Pattern[bytes], bytes], ...] = path_pair
    if old_name != new_name:
        name = re.escape(old_name.encode())
        patterns = [
            rb"(?m)^[ \t]*(?:#{1,6}[ \t]+)?(" + name + rb")[ \t]*\r?$",
            rb"(?m)(?:[\"']name[\"']|^[ \t]*name)[ \t]*[:=][ \t]*[\"'](" + name + rb")[\"']",
        ]
        if old_repo is not None:
            owner = re.escape(old_repo.split("/", 1)[0].encode())
            patterns.append(
                rb"(?:https?://github\.com/|git@github\.com:)"
                + owner
                + rb"/("
                + name
                + rb")(?=\.git(?:$|[^A-Za-z0-9_.-])|$|[/\s\"'`<>)#?])"
            )
        repo_pairs += tuple((re.compile(pattern), new_name.encode()) for pattern in patterns)
    for path in readable_files(old_root, project=True, non_git=non_git, include_local_state=include_local_state):
        if path == codex_config or is_managed_codex_state(path, codex_home):
            continue
        occurrences = count_pairs(path, repo_pairs)
        if occurrences:
            replacements.append(Replacement(path, repo_pairs, occurrences))
    return sorted(replacements, key=lambda item: str(item.path))


def has_git_metadata(directory: Path) -> bool:
    marker = directory / ".git"
    return marker.exists(follow_symlinks=False) or (
        (directory / "HEAD").is_file() and (directory / "objects").is_dir() and (directory / "refs").is_dir()
    )


def check_plain_project(root: Path) -> None:
    def fail(error: OSError) -> None:
        raise error

    # Even excluded directories move with the project. Check them for Git metadata without reading their files.
    for directory, names, files in root.walk(on_error=fail):
        if ".git" in names or ".git" in files or ("HEAD" in files and "objects" in names and "refs" in names):
            raise RenameError(f"nested or bare Git repository is not supported: {directory}")


def preflight(
    new_name: str,
    destination: str | None = None,
    *,
    include_local_state: bool = False,
    renamed_from: Path | None = None,
    local_move: bool = False,
) -> dict[str, object]:
    if local_move and destination is None:
        raise RenameError("--local-move requires source and destination paths")
    if not new_name or (destination is None and (new_name.startswith(".") or "/" in new_name)):
        raise RenameError(f"invalid project name or source: {new_name!r}")

    source = Path(new_name).expanduser() if destination is not None else Path.cwd()
    if source.is_symlink() or not source.is_dir():
        raise RenameError(f"source must be a directory, not a symlink: {source}")
    old_root = source.resolve(strict=True)
    if not old_root.name:
        raise RenameError("cannot relocate the filesystem root")
    if renamed_from is not None and (
        destination is None
        or renamed_from.parent != old_root.parent
        or renamed_from.exists()
        or renamed_from.is_symlink()
    ):
        raise RenameError("--renamed-from requires a move and the absolute path of a vacated sibling directory")
    marker = old_root / ".git"
    non_git = not marker.exists(follow_symlinks=False)
    if non_git:
        if any(has_git_metadata(parent) for parent in old_root.parents):
            raise RenameError("source must be the repository root or a project outside Git")
    else:
        if marker.is_symlink() or not marker.is_dir():
            raise RenameError("linked worktrees and external Git directories are not supported")
        if Path(run("git", "rev-parse", "--show-toplevel", cwd=old_root)).resolve() != old_root:
            raise RenameError("source must be the repository root")
        status = run("git", "status", "--short", cwd=old_root)
        if status:
            raise RenameError(f"working tree is not clean:\n{status}")

    old_name = old_root.name
    new_root = Path(destination).expanduser().absolute() if destination is not None else old_root.parent / new_name
    new_root = new_root.parent.resolve() / new_root.name
    if new_root.exists(follow_symlinks=False):
        raise RenameError(f"target folder already exists: {new_root}")
    if destination is not None:
        if local_move and new_root.name == old_name:
            raise RenameError("--local-move requires different folder names")
        if not local_move and new_root.name != old_name:
            raise RenameError("different folder names require --local-move to preserve identity or a rename first")
        # A move changes the path only. Keep the project identity even when the folder name changes.
        new_name = old_name
    if new_root.is_relative_to(old_root):
        raise RenameError(f"target folder is inside the source project: {new_root}")
    parents = []
    parent = new_root.parent
    while not parent.exists():
        parents.append(parent)
        parent = parent.parent
    if not parent.is_dir():
        raise RenameError(f"target parent is not a directory: {parent}")

    if non_git:
        if any(has_git_metadata(folder) for folder in (parent, *parent.parents)):
            raise RenameError("target must be outside Git for a non-Git project")
        check_plain_project(old_root)

    local_only = non_git or not run("git", "remote", cwd=old_root)
    if local_only:
        owner = old_repo = new_repo = remote = new_remote = None
        token = f"local:{old_name}->{new_name}"
    else:
        repo = json.loads(run("gh", "repo", "view", "--json", "nameWithOwner,sshUrl,url", cwd=old_root))
        old_repo = repo["nameWithOwner"]
        owner, repo_name = old_repo.split("/", 1)
        if destination is None and repo_name != old_name:
            raise RenameError(f"repo/folder mismatch: {repo_name} vs {old_name}")
        new_repo = old_repo if destination is not None else f"{owner}/{new_name}"
        token = f"{old_repo}->{new_repo}"

        remote = run("git", "remote", "get-url", "origin", cwd=old_root)
        if destination is not None:
            new_remote = remote
        elif remote.startswith("git@github.com:"):
            new_remote = f"git@github.com:{owner}/{new_name}.git"
        elif remote.startswith("https://github.com/"):
            new_remote = f"https://github.com/{owner}/{new_name}.git"
        else:
            new_remote = f"git@github.com:{owner}/{new_name}.git"

    if destination is not None:
        prior = f"{renamed_from}->" if renamed_from is not None else ""
        token = f"move:{prior}{old_root}->{new_root}"
    claude_projects, codex_home = continuity_paths()
    pinned = pinned_claude_project()
    old_claude = claude_projects / (pinned or claude_project_name(old_root))
    new_claude = claude_projects / (pinned or claude_project_name(new_root))
    owners = set()
    if (
        not claude_projects.is_symlink()
        and not old_claude.is_symlink()
        and not codex_home.is_relative_to(old_claude)
        and not is_managed_codex_state(old_claude, codex_home)
    ):
        owners = claude_store_owners(old_claude, old_root, pinned=bool(pinned))
    claude_active = "matching" in owners or (not pinned and owners == {"unknown"})
    shared_claude = not pinned and "matching" in owners and "foreign" in owners
    move_claude = claude_active and not shared_claude and old_claude != new_claude
    if move_claude and (new_claude.exists() or new_claude.is_symlink()):
        raise RenameError(f"target Claude project directory exists: {new_claude}")

    codex_resume = codex_resume_cwds(codex_home / "sessions", old_root, new_root, renamed_from=renamed_from)
    desktop = plan_desktop(codex_home, old_root, new_root)
    if codex_home.is_relative_to(old_root) and desktop.summary():
        raise RenameError("cannot move the Codex home during a Desktop settings transaction")
    replacements = collect_replacements(
        old_root,
        new_root,
        old_name,
        new_name,
        continuity_active=claude_active or bool(codex_resume),
        old_repo=old_repo,
        non_git=non_git,
        include_local_state=include_local_state,
    )
    return {
        "old_root": old_root,
        "new_root": new_root,
        "old_name": old_name,
        "new_name": new_name,
        "owner": owner,
        "old_repo": old_repo,
        "new_repo": new_repo,
        "non_git": non_git,
        "local_only": local_only,
        "rename_github": not local_only and destination is None,
        "create_parents": list(reversed(parents)),
        "old_remote": remote,
        "new_remote": new_remote,
        "old_claude": old_claude,
        "new_claude": new_claude,
        "move_claude": move_claude,
        "shared_claude_directory": shared_claude,
        "codex_resume": codex_resume,
        "desktop": desktop,
        "replacements": replacements,
        "confirm": token,
        "include_local_state": include_local_state,
    }


def preview(plan: dict[str, object]) -> dict[str, object]:
    replacements = plan["replacements"]
    assert isinstance(replacements, list)
    remote_mutations = (
        []
        if not plan["rename_github"]
        else [
            {"kind": "github-rename", "command": f"gh repo rename {plan['new_name']} --yes"},
            {"kind": "origin", "from": plan["old_remote"], "to": plan["new_remote"]},
        ]
    )
    return {
        "mode": "dry-run",
        "non_git": plan["non_git"],
        "local_only": plan["local_only"],
        "old_repo": plan["old_repo"],
        "new_repo": plan["new_repo"],
        "old_root": str(plan["old_root"]),
        "new_root": str(plan["new_root"]),
        "old_remote": plan["old_remote"],
        "new_remote": plan["new_remote"],
        "rename_github": plan["rename_github"],
        "confirmation_token": plan["confirm"],
        "shared_claude_directory": plan["shared_claude_directory"],
        "include_local_state": plan["include_local_state"],
        "codex_resume": plan["codex_resume"],
        "codex_desktop": plan["desktop"].summary(),
        "mutations": [
            *remote_mutations,
            *[{"kind": "create-parent", "path": str(parent)} for parent in plan["create_parents"]],
            {"kind": "folder", "from": str(plan["old_root"]), "to": str(plan["new_root"])},
            {
                "kind": "claude-project-folder",
                "enabled": plan["move_claude"],
                "from": str(plan["old_claude"]),
                "to": str(plan["new_claude"]),
            },
            {
                "kind": "literal-replacements",
                "files": [{"path": str(item.path), "occurrences": item.occurrences} for item in replacements],
            },
        ],
        "rollback": (
            "Back up replacement files. On failure, restore files, Codex Desktop settings, folders, origin, "
            "and the GitHub name. Remove newly created empty parent directories."
        ),
    }


def moved_path(path: Path, plan: dict[str, object]) -> Path:
    old_root = plan["old_root"]
    new_root = plan["new_root"]
    old_claude = plan["old_claude"]
    new_claude = plan["new_claude"]
    assert all(isinstance(item, Path) for item in (old_root, new_root, old_claude, new_claude))
    try:
        return new_root / path.relative_to(old_root)
    except ValueError:
        pass
    if plan["move_claude"]:
        try:
            return new_claude / path.relative_to(old_claude)
        except ValueError:
            pass
    return path


def apply(plan: dict[str, object]) -> dict[str, object]:
    old_root = plan["old_root"]
    new_root = plan["new_root"]
    old_claude = plan["old_claude"]
    new_claude = plan["new_claude"]
    replacements = plan["replacements"]
    assert isinstance(old_root, Path) and isinstance(new_root, Path)
    assert isinstance(old_claude, Path) and isinstance(new_claude, Path)
    assert isinstance(replacements, list)

    backup_dir = Path(tempfile.mkdtemp(prefix="project-relocate-rollback-"))
    backups: dict[Path, Path] = {}
    updated: list[Path] = []
    github_done = remote_done = repo_moved = claude_moved = False
    created_parents: list[Path] = []
    rollback_errors: list[str] = []
    try:
        for index, item in enumerate(replacements):
            backup = backup_dir / str(index)
            shutil.copy2(item.path, backup)
            backups[item.path] = backup

        with plan["desktop"].transaction():
            if plan["rename_github"]:
                run("gh", "repo", "rename", str(plan["new_name"]), "--yes", cwd=old_root)
                github_done = True
                run("git", "remote", "set-url", "origin", str(plan["new_remote"]), cwd=old_root)
                remote_done = True
            for parent in plan["create_parents"]:
                parent.mkdir()
                created_parents.append(parent)
            old_root.rename(new_root)
            repo_moved = True
            if plan["move_claude"]:
                old_claude.rename(new_claude)
                claude_moved = True

            for item in replacements:
                target = moved_path(item.path, plan)
                data, _ = replace_pairs(target.read_bytes(), item.pairs)
                fd, name = tempfile.mkstemp(prefix=".project-relocate-", dir=target.parent)
                temp = Path(name)
                try:
                    with os.fdopen(fd, "wb") as stream:
                        stream.write(data)
                    shutil.copymode(target, temp)
                    os.replace(temp, target)
                    updated.append(item.path)
                finally:
                    temp.unlink(missing_ok=True)
    except Exception as error:
        if isinstance(error, DesktopError) and error.rollback_failed:
            rollback_errors.append("restore Codex Desktop settings")
        for original in updated:
            try:
                target = moved_path(original, plan)
                target.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(backups[original], target)
            except Exception as rollback_error:
                rollback_errors.append(f"restore {original}: {rollback_error}")
        if claude_moved:
            try:
                new_claude.rename(old_claude)
            except Exception as rollback_error:
                rollback_errors.append(f"restore Claude directory: {rollback_error}")
        if repo_moved:
            try:
                new_root.rename(old_root)
                repo_moved = False
            except Exception as rollback_error:
                rollback_errors.append(f"restore repository folder: {rollback_error}")
        if remote_done:
            try:
                rollback_cwd = new_root if repo_moved else old_root
                run("git", "remote", "set-url", "origin", str(plan["old_remote"]), cwd=rollback_cwd)
            except Exception as rollback_error:
                rollback_errors.append(f"restore origin: {rollback_error}")
        if github_done:
            try:
                run("gh", "repo", "rename", str(plan["old_name"]), "--repo", str(plan["new_repo"]), "--yes")
            except Exception as rollback_error:
                rollback_errors.append(f"restore GitHub name: {rollback_error}")
        for parent in reversed(created_parents):
            try:
                parent.rmdir()
            except Exception as rollback_error:
                rollback_errors.append(f"remove created parent {parent}: {rollback_error}")
        detail = f"apply failed: {error}"
        if rollback_errors:
            detail += "; rollback incomplete: " + "; ".join(rollback_errors)
            detail += f". Backups retained at {backup_dir}"
        else:
            detail += "; rollback completed"
            try:
                shutil.rmtree(backup_dir)
            except OSError as cleanup_error:
                detail += f". Cannot remove backup directory {backup_dir}: {cleanup_error}"
        raise RenameError(detail) from error

    try:
        shutil.rmtree(backup_dir)
    except OSError as error:
        raise RenameError(f"rename applied. Cannot remove backup directory {backup_dir}: {error}") from error
    return {
        "mode": "apply",
        "status": "success",
        "non_git": plan["non_git"],
        "local_only": plan["local_only"],
        "repo": plan["new_repo"],
        "root": str(new_root),
        "remote": plan["new_remote"],
        "files_updated": len(replacements),
        "shared_claude_directory": plan["shared_claude_directory"],
        "codex_resume": plan["codex_resume"],
        "codex_desktop": plan["desktop"].summary(),
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("new_name", help="new project name, or source project path when destination is supplied")
    parser.add_argument("destination", nargs="?", help="destination path for a move")
    parser.add_argument(
        "--local-move", action="store_true", help="move to a different folder name while preserving project identity"
    )
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--dry-run", action="store_true")
    mode.add_argument("--apply", action="store_true")
    parser.add_argument("--confirm")
    parser.add_argument(
        "--renamed-from", type=Path, help="also match Codex rollouts from the immediately preceding rename's old_root"
    )
    parser.add_argument(
        "--include-local-state",
        action="store_true",
        help="include explicitly authorized notes, dependencies, caches, and generated files",
    )
    args = parser.parse_args()
    try:
        plan = preflight(
            args.new_name,
            args.destination,
            include_local_state=args.include_local_state,
            renamed_from=args.renamed_from,
            local_move=args.local_move,
        )
        if args.apply and args.confirm != plan["confirm"]:
            raise RenameError(f"--apply requires --confirm {plan['confirm']!r}")
        result = apply(plan) if args.apply else preview(plan)
    except (DesktopError, RenameError, OSError) as error:
        print(f"project-relocate: {error}", file=sys.stderr)
        return 64
    print(json.dumps(result, indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
