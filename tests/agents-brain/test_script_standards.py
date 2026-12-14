"""Run the installed-style script checker from an unrelated project."""

import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CHECKER = ROOT / "skills/agents-brain/scripts/check-scripts.py"
PYTHON = '#!/usr/bin/env -S uv run --script\n# /// script\n# requires-python = ">=3.14"\n# dependencies = []\n# ///\n'
SHELL = "#!/bin/bash\n# Comment before strict mode\nset -euo pipefail\n"
BUN = "#!/usr/bin/env bun\n"
NODE = "#!/usr/bin/env node\n"
REASON = "# Python 3.11 required by the project's CPython 3.11 extension.\n"


class ScriptStandards(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.scripts = self.root / "sample skill" / "scripts"
        self.scripts.mkdir(parents=True)
        self.path = f"{ROOT / 'node_modules/.bin'}:{os.environ['PATH']}"

    def write(self, name, source, executable=True):
        target = self.scripts / name
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(source)
        target.chmod(0o755 if executable else 0o644)
        return target

    def check(self, *paths, errors=()):
        result = subprocess.run(
            [shutil.which("uv"), "run", CHECKER, "--", *(paths or [self.scripts])],
            cwd=self.root,
            env={**os.environ, "PATH": self.path, "MARKER": str(self.root / "executed")},
            text=True,
            capture_output=True,
            check=False,
        )
        self.assertEqual(result.returncode, int(bool(errors)), result.stderr)
        self.assertNotIn("Traceback", result.stderr)
        for error in errors:
            self.assertIn(error, result.stderr)

    def test_valid_helpers_ignore_local_configuration_and_never_execute(self):
        (self.root / "ruff.toml").write_text("invalid")
        (self.root / ".prettierrc.js").write_text("throw Error();")
        (self.root / ".shellcheckrc").write_text("invalid")
        self.write(
            "sub dir/-tool [x].py",
            PYTHON.replace("[]", '["example[extra]>=1,<2"]') + 'import os\n\nopen(os.environ["MARKER"], "w")\n',
        )
        self.write("common.py", "def add(a, b):\n    return a + b\n", False)
        self.write("task.sh", SHELL + "# ${name^^}\necho 'mapfile readarray declare -A'\ntouch \"$MARKER\"\n")
        self.write("cli.ts", BUN + 'await Bun.write(Bun.env.MARKER!, "ran");\n')
        self.write("cli.mjs", NODE + 'import fs from "node:fs";\n\nfs.writeFileSync(process.env.MARKER, "ran");\n')
        self.write("page.js", 'throw new Error("never run");\n', False)
        for name in ("node_modules/x/package.json", ".venv/bin/tool", ".cache/tmp", "__pycache__/bad.py", "other.pyc"):
            self.write(name, "ignored")
        self.check()
        self.assertFalse((self.root / "executed").exists())
        self.assertFalse((self.scripts / ".ruff_cache").exists())

    def test_metadata(self):
        cases = {
            "missing": PYTHON.splitlines()[0] + "\n",
            "version": PYTHON.replace("3.14", "3.13"),
            "duplicate": PYTHON * 2,
            "malformed": PYTHON.replace("[]", "["),
            "incomplete": PYTHON.replace("# dependencies = []\n", ""),
            "not_a_list": PYTHON.replace("[]", '"x"'),
            "nonstring": PYTHON.replace("[]", "[1]"),
            "invalid_requirement": PYTHON.replace("[]", '["!bad!"]'),
        }
        for name, source in cases.items():
            self.write(f"{name}.py", source)
        self.check(errors=[f"{name}.py:" for name in cases])

    def test_documented_older_python_uses_its_own_grammar_and_formatter(self):
        body = "from __future__ import annotations\n\ntry:\n    pass\nexcept (OSError, ValueError):\n    pass\n"
        self.write("cli.py", PYTHON.replace("3.14", "3.11,<3.12") + REASON + body)
        self.write("shared.py", REASON + body, False)
        self.write("default.py", PYTHON + "type Label = str\n")
        self.check()

    def test_python_exception_requires_a_matching_reason_and_compatible_code(self):
        older = PYTHON.replace("3.14", "3.11")
        cases = {
            "no_reason": older,
            "blank": older + "# Python 3.11 required by   \n",
            "mismatch": PYTHON + REASON,
            "empty_range": older.replace("3.11", "3.11,<3.11") + REASON,
            "newer": PYTHON.replace("3.14", "3.15") + REASON.replace("3.11", "3.15"),
            "syntax": older + REASON + "type Label = str\n",
        }
        for name, source in cases.items():
            self.write(f"{name}.py", source)
        self.write("shared.py", REASON + "type Label = str\n", False)
        self.check(errors=[*(f"{name}.py:" for name in cases), "shared.py:", "documented older target"])

    def test_modes_shebangs_and_unknown_paths(self):
        for suffix, source in [("py", PYTHON), ("sh", SHELL), ("ts", BUN), ("mjs", NODE)]:
            self.write(f"nonexec.{suffix}", source, False)
            self.write(f"bad.{suffix}", "#!/bin/false\n")
        self.write("guard.py", 'if __name__ == "__main__":\n    pass\n', False)
        self.write("group-only.sh", SHELL).chmod(0o654)
        self.write("bad.js", NODE, False)
        self.write("exec.js", "void 0;\n")
        self.write("nested/unknown.pl", "")
        (self.scripts / "link").symlink_to(self.root, target_is_directory=True)
        names = [p.name + ":" for p in self.scripts.iterdir() if p.name != "nested"]
        self.check(
            self.scripts, "missing", errors=[*names, "unknown.pl:", "symlinks", "missing:", "unknown script type"]
        )
        (self.root / "outside.py").write_text("value = 1\n")
        self.check(self.scripts / "link/outside.py", errors=["symlinks"])

    def test_syntax_lint_and_format(self):
        cases = {
            "compile.py": PYTHON + "return\n",
            "lint.py": PYTHON + "import sys\n",
            "format.py": PYTHON + "x=1\n",
            "strict.sh": SHELL.replace("-euo pipefail", "-eu"),
            "syntax.sh": SHELL + "if true\n",
            "lint.sh": SHELL + "echo $1\n",
            "format.sh": SHELL + "if true; then\n    echo ok\nfi\n",
            "syntax.mjs": NODE + "const x = ;\n",
            "syntax.ts": BUN + "const x: = 1;\n",
            "format.ts": BUN + "const x: number=1;\n",
            "common.mjs": NODE + 'const fs = require("node:fs");\n',
            "module.js": "export const x = 1;\n",
        }
        for name, source in cases.items():
            self.write(name, source, not name.endswith(".js"))
        self.check(errors=[*cases, "F401", "shellcheck", "shfmt", "prettier", "CommonJS"])

    def test_bash_four_features(self):
        for index, command in enumerate(("mapfile a", "readarray a", "declare -A a", 'echo "${1,,}"')):
            self.write(f"{index}.sh", SHELL + command + "\n")
        self.check(errors=["mapfile", "readarray", "option -A", "case conversion"])

    def test_feature_and_line_ending_drift(self):
        self.write("future.py", PYTHON + "from __future__ import annotations\n")
        self.write("legacy.py", PYTHON + "from typing import Optional\n\nx: Optional[int] = None\n")
        self.write("module.py", "x = 1\r\n", False)
        self.write("enum.ts", BUN + "enum X {\n  A,\n}\n")
        self.check(
            errors=["future import", "UP045", "LF line endings", "enum.ts:", "ERR_UNSUPPORTED_TYPESCRIPT_SYNTAX"]
        )

    def test_bun_macros_are_disabled_before_module_resolution(self):
        self.write("macro.ts", BUN + 'import { run } from "./missing.js" with { type: "macro" };\n\nrun();\n')
        self.check(errors=["Macros are disabled"])

    def test_wrong_versions_and_missing_tools(self):
        tools = self.root / "bin"
        tools.mkdir()
        for name, version in (("node", "v23.1.0"), ("bun", "1.3.9"), ("prettier", "2.0.0")):
            tool = tools / name
            tool.write_text(f"#!/bin/bash\necho {version}\n")
            tool.chmod(0o755)
        self.path = str(tools)
        self.write("tool.ts", BUN)
        self.write("tool.mjs", NODE)
        self.write("browser.js", "void 0;\n", False)
        self.write("tool.sh", SHELL)
        self.check(errors=["node >=24", "bun >=1.4", "prettier 3.x", "shfmt"])


if __name__ == "__main__":
    unittest.main()
