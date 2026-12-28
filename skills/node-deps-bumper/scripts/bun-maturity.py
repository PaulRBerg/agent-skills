#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.14"
# dependencies = []
# ///
"""Print Taze arguments for the inherited Bun release-age policy."""

import argparse
import json
import sys
from pathlib import Path

from bun_preflight import check_updates, policy_for


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exclude-supported", action="store_true")
    parser.add_argument("--accepted-plan", type=Path)
    args = parser.parse_args()

    if args.accepted_plan:
        plan = json.loads(args.accepted_plan.read_text())
        check_updates(Path.cwd(), plan["updates"], preview=False)
    age, excludes = policy_for(Path.cwd())
    if age:
        print("--maturity-period")
        print((age + 86399) // 86400)
        if excludes and args.exclude_supported:
            print("--maturity-period-exclude")
            print(",".join(excludes))


if __name__ == "__main__":
    try:
        main()
    except (OSError, KeyError, TypeError, ValueError) as error:
        print(f"ERROR: {error}", file=sys.stderr)
        sys.exit(1)
