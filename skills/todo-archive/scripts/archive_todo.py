#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.14"
# dependencies = []
# ///
import argparse
import datetime as dt
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
from collections.abc import Iterable
from dataclasses import dataclass, field

TASK_RE = re.compile(r"^(\s*)([-*+])\s+\[([ xX])\]\s+(.*?)(\r?\n)?$")
HEADING_RE = re.compile(r"^(#{1,6})\s+\S.*$")
BLANK_RE = re.compile(r"^\s*$")
FENCE_RE = re.compile(r"^[ \t]*(`{3,}|~{3,})([^\r\n]*)")


@dataclass
class Node:
    kind: str
    line: str = ""
    level: int = 0
    indent: int = -1
    checked: bool | None = None
    archive: bool | None = None
    marker: str = "-"
    text: str = ""
    children: list[Node] = field(default_factory=list)


def main() -> int:
    parser = argparse.ArgumentParser(description="Archive checked Markdown tasks from .ai/TODO.md into .ai/todos/.")
    parser.add_argument("--root", default=None, help="repository root; defaults to git root or cwd")
    parser.add_argument("--date", default=None, help="YYYY-MM-DD or YYYY_MM_DD; defaults to today")
    parser.add_argument("--dry-run", action="store_true", help="print rendered outputs without writing")
    parser.add_argument(
        "--hint",
        default=None,
        help="archive only the section whose heading contains this text (case-insensitive)",
    )
    args = parser.parse_args()

    root = resolve_root(args.root)
    todo_path = root / ".ai" / "TODO.md"
    if not todo_path.exists():
        print(f"TODO.md not found: {todo_path}", file=sys.stderr)
        return 1

    archive_date = normalize_date(args.date)
    archive_path = root / ".ai" / "todos" / archive_date[:7] / f"{archive_date[-2:]}.md"

    todo_target = todo_path.resolve()
    source = todo_target.read_bytes().decode("utf-8")
    tree = parse_document(source.splitlines(keepends=True))

    matched = collect_matching_headings(tree, args.hint)
    if args.hint is not None and not matched:
        print(f"No heading matched hint {args.hint!r} in {todo_path}", file=sys.stderr)
        headings = [heading_text(node) for node in iter_headings(tree)]
        if headings:
            print("Available sections:", file=sys.stderr)
            for heading in headings:
                print(f"  - {heading}", file=sys.stderr)
        return 1

    mark_tasks(tree, args.hint, in_section=args.hint is None)
    archive_count = count_tasks(tree, True)
    remaining_count = count_tasks(tree, False)

    if archive_count == 0:
        scope = f" in section matching {args.hint!r}" if args.hint else ""
        print(f"No checked tasks found{scope} in {todo_path}; no archive written.")
        print(f"Tasks remaining: {remaining_count}")
        return 0

    new_archive_text = finalize(render(tree, True), fallback_heading="# TODO\n")
    archive_target = archive_path.resolve()
    existing_archive_text = archive_target.read_bytes().decode("utf-8") if archive_target.exists() else None
    archive_text = (
        merge_archive_text(existing_archive_text, new_archive_text)
        if existing_archive_text is not None
        else new_archive_text
    )
    first_heading = next(iter_headings(tree), None)
    remaining_text = finalize(render(tree, False), fallback_heading=first_heading.line if first_heading else "# TODO\n")

    if args.dry_run:
        print(f"TODO: {todo_path}")
        print(f"ARCHIVE: {archive_path}")
        if matched:
            print(f"Section(s): {', '.join(matched)}")
        if existing_archive_text is not None:
            print(f"NOTE: {archive_path.name} exists; this batch will be merged into it.")
        print(f"Checked tasks to archive: {archive_count}")
        print(f"Tasks remaining: {remaining_count}")
        print("\n--- .ai/TODO.md ---")
        print(remaining_text, end="")
        print("\n--- archive ---")
        print(archive_text, end="")
        return 0

    try:
        archive_path.parent.mkdir(parents=True, exist_ok=True)
        write_atomically(archive_target, archive_text)
    except OSError as error:
        print(f"Could not write {archive_path}: {error}", file=sys.stderr)
        return 1

    try:
        write_atomically(todo_target, remaining_text)
    except OSError as error:
        print(f"Could not rewrite {todo_path}: {error}", file=sys.stderr)
        try:
            if archive_target.read_bytes() != archive_text.encode("utf-8"):
                raise OSError("archive changed after writing")
            if existing_archive_text is None:
                archive_target.unlink()
            else:
                write_atomically(archive_target, existing_archive_text)
        except OSError as rollback_error:
            print(f"Could not restore {archive_path}: {rollback_error}", file=sys.stderr)
        return 1

    print(f"Archived checked tasks: {archive_count}")
    if matched:
        print(f"Section(s): {', '.join(matched)}")
    print(f"Tasks remaining: {remaining_count}")
    print(f"Rewrote: {todo_path}")
    if existing_archive_text is not None:
        print(f"Merged: {archive_path}")
    else:
        print(f"Created: {archive_path}")
    return 0


def write_atomically(path: pathlib.Path, text: str) -> None:
    with tempfile.TemporaryDirectory(prefix=".todo-archive-", dir=path.parent, ignore_cleanup_errors=True) as scratch:
        temporary = pathlib.Path(scratch) / path.name
        temporary.write_bytes(text.encode("utf-8"))
        if path.exists():
            shutil.copymode(path, temporary)
        temporary.replace(path)


def resolve_root(root_arg: str | None) -> pathlib.Path:
    if root_arg:
        return pathlib.Path(root_arg).expanduser().resolve()

    try:
        result = subprocess.run(
            ["git", "rev-parse", "--show-toplevel"],
            check=True,
            capture_output=True,
            text=True,
        )
    except OSError, subprocess.CalledProcessError:
        return pathlib.Path.cwd().resolve()

    return pathlib.Path(result.stdout.strip()).resolve()


def normalize_date(value: str | None) -> str:
    if value is None:
        return dt.date.today().isoformat()

    normalized = value.replace("_", "-")
    try:
        dt.date.fromisoformat(normalized)
    except ValueError:
        raise SystemExit("--date must be YYYY-MM-DD or YYYY_MM_DD")
    return normalized


def merge_archive_text(existing_text: str, new_text: str) -> str:
    """Append a newly archived batch, omitting an identical leading H1.

    Daily archives normally begin with the same top-level heading as the source
    TODO. Keeping it once makes repeated same-day archives read as one document.
    Other content is intentionally left untouched and batches remain ordered by
    archive time.
    """
    existing_heading = leading_h1(existing_text)
    new_heading = leading_h1(new_text)
    if existing_heading is not None and new_heading is not None:
        existing_line, _ = existing_heading
        new_line, new_end = new_heading
        if existing_line == new_line:
            new_text = new_text[new_end:].lstrip("\r\n")

    return existing_text.rstrip("\r\n") + "\n\n" + new_text.lstrip("\r\n")


def leading_h1(text: str) -> tuple[str, int] | None:
    """Return the first non-blank H1 line and its end offset, if present."""
    offset = 0
    for line in text.splitlines(keepends=True):
        end = offset + len(line)
        if BLANK_RE.match(line):
            offset = end
            continue
        if re.match(r"^#\s+\S.*(?:\r?\n)?$", line):
            return line.rstrip("\r\n"), end
        return None
    return None


def markdown_blocks(lines: Iterable[str]) -> Iterable[str]:
    """Keep each fenced code block together as one literal chunk."""
    fence = ""
    block: list[str] = []
    for line in lines:
        match = FENCE_RE.match(line)
        if fence:
            block.append(line)
            if match and match[1].startswith(fence) and not match[2].strip(" \t"):
                yield "".join(block)
                fence = ""
                block.clear()
        elif match and (match[1][0] == "~" or "`" not in match[2]):
            fence = match[1]
            block.append(line)
        else:
            yield line
    if block:
        yield "".join(block)


def parse_document(lines: Iterable[str]) -> Node:
    root = Node("root")
    stack: list[Node] = [root]

    for line in markdown_blocks(lines):
        heading_match = HEADING_RE.match(line)
        if heading_match:
            level = len(heading_match.group(1))
            while len(stack) > 1 and (
                stack[-1].kind == "task" or (stack[-1].kind == "heading" and stack[-1].level >= level)
            ):
                stack.pop()
            node = Node("heading", line=line, level=level)
            stack[-1].children.append(node)
            stack.append(node)
            continue

        task_match = TASK_RE.match(line)
        if task_match:
            indent_text, marker, box, text, _newline = task_match.groups()
            indent = len(indent_text.expandtabs(4))
            while stack[-1].kind == "task" and stack[-1].indent >= indent:
                stack.pop()
            node = Node(
                "task",
                line=line,
                indent=indent,
                checked=box.lower() == "x",
                marker=marker,
                text=text,
            )
            stack[-1].children.append(node)
            stack.append(node)
            continue

        if stack[-1].kind == "task" and not is_task_continuation(line, stack[-1].indent):
            while stack[-1].kind == "task":
                stack.pop()

        stack[-1].children.append(Node("raw", line=line))

    return root


def is_task_continuation(line: str, task_indent: int) -> bool:
    if BLANK_RE.match(line):
        return True
    return leading_spaces(line) > task_indent


def leading_spaces(line: str) -> int:
    return len(line.expandtabs(4)) - len(line.expandtabs(4).lstrip(" "))


def heading_text(node: Node) -> str:
    return re.sub(r"^#{1,6}\s+", "", node.line).strip()


def iter_headings(node: Node) -> Iterable[Node]:
    for child in node.children:
        if child.kind == "heading":
            yield child
        yield from iter_headings(child)


def heading_matches(node: Node, hint: str) -> bool:
    return hint.lower() in heading_text(node).lower()


def collect_matching_headings(node: Node, hint: str | None) -> list[str]:
    if hint is None:
        return []
    return [heading_text(h) for h in iter_headings(node) if heading_matches(h, hint)]


def mark_tasks(node: Node, hint: str | None, in_section: bool) -> None:
    """Mark every task with whether it belongs in the archive output.

    A task is archived when it is checked and within scope. Scope is the whole
    document when no hint is given, or the subtree of any heading matching the
    hint otherwise. Once inside a matched section, all descendants stay in scope.
    """
    if node.kind == "task":
        node.archive = bool(node.checked) and in_section

    child_in_section = in_section
    if node.kind == "heading" and hint is not None and heading_matches(node, hint):
        child_in_section = True

    for child in node.children:
        mark_tasks(child, hint, child_in_section)


def count_tasks(node: Node, archive: bool) -> int:
    total = 1 if node.kind == "task" and node.archive is archive else 0
    return total + sum(count_tasks(child, archive) for child in node.children)


def has_task(node: Node, archive: bool) -> bool:
    return count_tasks(node, archive) > 0


def render(node: Node, archive: bool) -> str:
    if node.kind == "root":
        if not archive:
            return "".join(render(child, archive) for child in node.children)
        return "".join(render(child, archive) for child in node.children if has_task(child, archive))

    if node.kind == "heading":
        if not archive:
            children = "".join(render(child, archive) for child in node.children)
            return node.line + children if children.strip() else ""
        if not has_task(node, archive):
            return ""
        return node.line + "".join(render(child, archive) for child in node.children)

    if node.kind == "task":
        if not has_task(node, archive):
            return ""
        if node.archive is archive:
            first_line = node.line
        else:
            first_line = context_line(node)
        return first_line + "".join(render(child, archive) for child in node.children)

    if node.kind == "raw":
        return node.line

    raise AssertionError(f"unknown node kind: {node.kind}")


def context_line(node: Node) -> str:
    newline = "\n" if node.line.endswith("\n") else ""
    return f"{' ' * node.indent}{node.marker} {node.text}{newline}"


def finalize(text: str, fallback_heading: str) -> str:
    cleaned: list[str] = []
    blank_count = 0
    for line in markdown_blocks(text.splitlines(keepends=True)):
        if BLANK_RE.match(line):
            blank_count += 1
            if cleaned and blank_count <= 2:
                cleaned.append(line)
            continue

        if HEADING_RE.match(line) and cleaned and not BLANK_RE.match(cleaned[-1]):
            cleaned.append("\n")
        blank_count = 0
        cleaned.append(line)

    while cleaned and BLANK_RE.match(cleaned[-1]):
        cleaned.pop()
    text = "".join(cleaned)
    if not text.strip():
        text = fallback_heading
    if not text.endswith("\n"):
        text += "\n"
    return text


if __name__ == "__main__":
    raise SystemExit(main())
