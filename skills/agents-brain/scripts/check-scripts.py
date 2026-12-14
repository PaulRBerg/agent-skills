#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.14"
# dependencies = ["packaging>=25"]
# ///
"""Validate skill helpers without executing them or loading the target project's tool configuration."""

import argparse
import ast
import json
import re
import subprocess
import sys
import tomllib
from functools import cache
from pathlib import Path

from packaging.requirements import Requirement
from packaging.specifiers import SpecifierSet

DEFAULT_MINOR = 14
SHEBANGS = {
    ".py": "#!/usr/bin/env -S uv run --script",
    ".sh": "#!/bin/bash",
    ".ts": "#!/usr/bin/env bun",
    ".mjs": "#!/usr/bin/env node",
}
SKIP_DIRS = {
    ".cache",
    ".git",
    ".mypy_cache",
    ".pytest_cache",
    ".ruff_cache",
    ".venv",
    "__pycache__",
    "node_modules",
    "venv",
}


def run(*command: str, source: str = "") -> str:
    # Feed stdin from a neutral directory so filenames cannot become flags or globs.
    result = subprocess.run(command, cwd="/", input=source, text=True, capture_output=True, check=False)
    if result.returncode:
        raise ValueError(f"{' '.join(command)} failed\n{result.stdout}{result.stderr}".rstrip())
    return result.stdout


@cache
def version(tool: str, major: int, minor: int = 0, *, exact_major: bool = False) -> None:
    output = run(tool, "--version").strip()
    match = re.match(r"v?(\d+)\.(\d+)", output)
    if not match or (int(match[1]), int(match[2])) < (major, minor) or (exact_major and int(match[1]) != major):
        expected = f"{major}.x" if exact_major else f">={major}.{minor}"
        raise ValueError(f"expected {tool} {expected}, found {output!r}")


def python_minor(header: str) -> int:
    if not header.startswith("# Python 3.") or "required by" not in header:
        return DEFAULT_MINOR
    match = re.fullmatch(r"# Python 3\.(\d{1,2}) required by \S.*", header)
    if not match or not 7 <= int(match[1]) < DEFAULT_MINOR:
        raise ValueError("expected an older supported target and reason, e.g. '# Python 3.11 required by the host SDK'")
    return int(match[1])


def check_metadata(lines: list[str]) -> int:
    if lines[1:2] != ["# /// script"] or lines.count("# /// script") != 1 or "# ///" not in lines:
        raise ValueError("expected one PEP 723 script block directly after the shebang")
    end = lines.index("# ///")
    block = lines[2:end]
    if any(line != "#" and not line.startswith("# ") for line in block):
        raise ValueError("invalid PEP 723 comment in script block")
    metadata = tomllib.loads("\n".join(line[2:] for line in block))
    minor = python_minor(lines[end + 1] if end + 1 < len(lines) else "")
    required = metadata.get("requires-python")
    if minor == DEFAULT_MINOR:
        if required != f">=3.{DEFAULT_MINOR}":
            raise ValueError('expected requires-python = ">=3.14" or a documented older target after the script block')
    else:
        bounds = SpecifierSet(required if isinstance(required, str) else "")
        if f"3.{minor}" not in bounds or not any(str(spec) == f">=3.{minor}" for spec in bounds):
            raise ValueError(f"requires-python must start at the documented Python 3.{minor} minimum")
    dependencies = metadata.get("dependencies")
    if not isinstance(dependencies, list) or not all(isinstance(dep, str) for dep in dependencies):
        raise ValueError("expected dependencies = [] or a list of Python requirement strings")
    for dep in dependencies:
        Requirement(dep)
    return minor


def is_entry_point(node: ast.stmt) -> bool:
    if isinstance(node, ast.If):
        return any(isinstance(n, ast.Name) and n.id == "__name__" for n in ast.walk(node.test))
    return isinstance(node, ast.Raise) or (isinstance(node, ast.Expr) and isinstance(node.value, ast.Call))


def check_python(source: str, executable: bool) -> None:
    lines = source.splitlines()
    minor = check_metadata(lines) if executable else python_minor(source.partition("\n")[0])
    tree = ast.parse(source, feature_version=(3, minor))
    compile(tree, "<script>", "exec")
    if minor == DEFAULT_MINOR and any(
        isinstance(node, ast.ImportFrom)
        and node.module == "__future__"
        and any(alias.name == "annotations" for alias in node.names)
        for node in tree.body
    ):
        raise ValueError("use native Python 3.14 annotations without a future import")
    if not executable and (source.startswith("#!") or "# /// script" in lines or any(map(is_entry_point, tree.body))):
        raise ValueError("Python entry points must be executable; imported modules omit the shebang and script block")
    flags = ["--isolated", "--no-cache", "--target-version", f"py3{minor}", "--line-length", "120"]
    run("uvx", "ruff@0.17.1", "check", *flags, "--select", "E4,E7,E9,F,I,UP", "-", source=source)
    run("uvx", "ruff@0.17.1", "format", *flags, "--check", "-", source=source)


def check_bash_node(node: dict) -> dict:
    # Inspect shfmt's syntax tree so comments, examples and literal strings stay valid.
    match node.get("Type"):
        case "CallExpr":
            for arg in node.get("Args", []):
                word = arg["Parts"][0].get("Value")
                if word in ("mapfile", "readarray"):
                    raise ValueError(f"Bash 3.2 does not support {word}")
                if word not in ("builtin", "command"):
                    break
        case "DeclClause":
            for arg in node.get("Args", []):
                if arg.get("Naked") and "Value" in arg:
                    option = arg["Value"]["Parts"][0].get("Value", "")
                    if re.fullmatch(r"-[a-zA-Z]*[An][a-zA-Z]*", option):
                        raise ValueError(f"Bash 3.2 does not support declaration option {option}")
        case "ParamExp":
            if node.get("Exp", {}).get("Op") in ("^", "^^", ",", ",,"):
                raise ValueError("Bash 3.2 does not support case conversion")
    return node


def check_shell(source: str) -> None:
    commands = (line.strip() for line in source.splitlines() if line.strip() and not line.lstrip().startswith("#"))
    if next(commands, "") != "set -euo pipefail":
        raise ValueError("first command must be set -euo pipefail")
    run("/bin/bash", "-n", source=source)
    json.loads(run("shfmt", "-ln", "bash", "--to-json", source=source), object_hook=check_bash_node)
    run("shfmt", "-ln", "bash", "-i", "2", "-ci", "-bn", "-d", source=source)
    run("shellcheck", "--norc", "-s", "bash", "-", source=source)


def check_javascript(source: str, suffix: str) -> None:
    if re.search(r"(?m)^\s*(?:(?:const|let|var)\s+.+?=\s*)?require\s*\(|^\s*(?:module\.exports|exports\.)", source):
        raise ValueError("CommonJS is unsupported; use ESM for CLI helpers and plain JavaScript for browser snippets")
    if suffix == ".ts":
        version("bun", 1, 4)
        run(
            "bun",
            "--no-install",
            "--no-env-file",
            "-e",
            'new Bun.Transpiler({loader: "ts", macro: false}).scan(await Bun.stdin.text())',
            source=source,
        )
        version("node", 24)
        run(
            "node",
            "-e",
            'require("node:module").stripTypeScriptTypes(require("node:fs").readFileSync(0, "utf8"))',
            source=source,
        )
    elif suffix == ".mjs":
        version("node", 24)
        run("node", "--check", "--input-type=module", source=source)
    else:
        run("node", "-e", 'new (require("node:vm").Script)(require("node:fs").readFileSync(0, "utf8"))', source=source)
    version("prettier", 3, exact_major=True)
    parser = "typescript" if suffix == ".ts" else "babel"
    run(
        "prettier",
        "--no-config",
        "--no-editorconfig",
        "--parser",
        parser,
        "--print-width",
        "120",
        "--check",
        source=source,
    )


def check_file(path: Path) -> None:
    if not path.is_file():
        raise ValueError("expected a regular file or scripts directory")
    suffix = path.suffix
    if suffix not in SHEBANGS and suffix != ".js":
        raise ValueError("unknown script type; expected .py, .sh, .ts, .mjs or .js")
    source = path.read_bytes().decode()
    if "\r" in source:
        raise ValueError("use LF line endings")
    executable = bool(path.stat().st_mode & 0o100)
    if suffix == ".js":
        if executable or source.startswith("#!"):
            raise ValueError("browser snippets must be nonexecutable and omit the shebang")
    elif suffix != ".py" or executable:
        if not executable:
            raise ValueError("CLI helper must be executable")
        if source.partition("\n")[0] != SHEBANGS[suffix]:
            raise ValueError(f"expected {SHEBANGS[suffix]}")
    if suffix == ".py":
        check_python(source, executable)
    elif suffix == ".sh":
        check_shell(source)
    else:
        check_javascript(source, suffix)


def check(path: Path) -> bool:
    try:
        # A scoped file argument can also cross a symlink inside scripts/.
        if path.is_symlink() or any(
            parent.is_symlink() for parent in path.absolute().parents if "scripts" in parent.parts
        ):
            raise ValueError("symlinks are unsupported in scripts directories")
        if path.is_dir():
            passed = True
            for child in sorted(path.iterdir()):
                if (child.name in SKIP_DIRS and child.is_dir()) or (
                    child.suffix in {".pyc", ".pyo"} and child.is_file()
                ):
                    continue
                if not check(child):
                    passed = False
            return passed
        check_file(path)
    except (OSError, ValueError, SyntaxError) as error:
        print(f"{path}: {error}", file=sys.stderr)
        return False
    return True


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("paths", type=Path, nargs="+", help="script file or scripts directory")
    results = [check(path) for path in parser.parse_args().paths]
    return int(not all(results))


if __name__ == "__main__":
    sys.exit(main())
