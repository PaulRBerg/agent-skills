#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.14"
# dependencies = ["weasyprint==70.0", "pillow==13.0.0"]
# ///
"""Build a localized external audit and deliver the reviewed reports."""

import argparse
import io
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from datetime import date
from pathlib import Path
from time import sleep
from urllib.parse import urlsplit

CHECKS = {
    "seo": {"crawl", "indexability", "canonical", "metadata", "links"},
    "geo": {"access", "html", "answers", "structure", "attribution"},
}
STATUSES = ("pass", "fail", "unverified", "na")


def is_romanian(language: str) -> bool:
    return language.partition("-")[0].lower() == "ro"


def require_text(obj: dict, fields: str) -> None:
    for key in fields.split():
        if not isinstance(obj, dict) or not isinstance(obj.get(key), str) or not obj[key].strip():
            raise ValueError(f"Expected nonempty text for {key}")


def items(obj: dict, key: str) -> list:
    if not isinstance(obj.get(key), list):
        raise TypeError(f"Expected a list for {key}")
    return obj[key]


def validate_urls(urls: list) -> None:
    for url in urls:
        if isinstance(url, str) and not re.search(r"\s", url):
            parsed = urlsplit(url)
            if parsed.scheme in ("http", "https") and parsed.hostname and parsed.username is None:
                continue
        raise ValueError("Expected an absolute HTTP(S) URL without credentials")


def validate_and_score(data: dict) -> dict:
    """Normalize the legacy AEO key in place, validate the audit, and calculate both grades."""
    require_text(data, "url date language brand title intro summary method")
    date.fromisoformat(data["date"])
    if "display_date" in data:
        require_text(data, "display_date")
    if not re.fullmatch(r"[a-zA-Z]{2,8}(?:-[a-zA-Z0-9]{1,8})*", data["language"]):
        raise ValueError("Expected a language tag such as ro or en-US")
    if not isinstance(data.get("limitations"), str):
        raise TypeError("Expected text for limitations")
    validate_urls([data["url"], *items(data, "urls")])
    if "author" not in data:
        raise ValueError("Expected author details or an explicit null")
    author = data["author"]
    if author is not None:
        require_text(author, "name email")
        if not re.fullmatch(r"[\w.+-]+@[\w.-]+", author["email"]):
            raise ValueError("Expected a plain author email address")
        if author.get("phone") is not None:
            require_text(author, "phone")
            if not re.fullmatch(r"\+?[0-9]+(?: [0-9]+)*", author["phone"]):
                raise ValueError("Expected phone digits with optional spaces and a leading plus sign")
    require_text(
        data.get("labels"),
        "author contact priorities method unavailable passed limitations developer scope checks findings "
        "evidence impact fix retest " + " ".join(STATUSES),
    )
    if len(items(data, "priorities")) > 3:
        raise ValueError("Expected at most three priorities")
    for priority in data["priorities"]:
        require_text(priority, "title detail")
    for finding in items(data, "findings"):
        require_text(finding, "id priority title evidence impact fix retest")
        if len(finding["id"].splitlines()) != 1 or finding["id"] != finding["id"].strip():
            raise ValueError("Expected a single-line finding ID")
        validate_urls(items(finding, "urls"))

    if "aeo" in data:
        if "geo" in data:
            raise ValueError("Expected one GEO section, not both geo and aeo")
        data["geo"] = data.pop("aeo")

    require_text(data.get("geo"), "explainer")
    scores = {}
    for group, expected in CHECKS.items():
        section = data.get(group)
        require_text(section, "description")
        checks = items(section, "checks")
        for check in checks:
            require_text(check, "id label status evidence")
            if check["status"] not in STATUSES:
                raise ValueError(f"Invalid {group} status for {check['id']}")
        if len(checks) != len(expected) or {check["id"] for check in checks} != expected:
            raise ValueError(f"Expected each {group} check once: {', '.join(sorted(expected))}")
        passed = sum(c["status"] == "pass" for c in checks)
        verified = passed + sum(c["status"] == "fail" for c in checks)
        grade = None
        if verified:
            grade = f"{round(10 * passed / verified, 1):g}/10"
            if is_romanian(data["language"]):
                grade = grade.replace(".", ",")
        scores[group] = {"passed": passed, "verified": verified, "grade": grade}
    return scores


def logo_png(path: Path) -> bytes:
    from PIL import Image

    if not path.is_file() or path.stat().st_size > 5 * 1024**2:
        raise ValueError("Expected a local logo of at most 5 MiB")
    try:
        with Image.open(path, formats=("PNG", "JPEG", "WEBP")) as image:
            if image.width * image.height > 4_000_000:
                raise ValueError("Logo exceeds four megapixels")
            pixels = image.convert("RGBA")
    except (OSError, Image.DecompressionBombError) as error:
        raise ValueError("Expected a valid PNG, JPEG or WebP logo") from error
    pixels.info.clear()
    output = io.BytesIO()
    pixels.save(output, format="PNG")
    return output.getvalue()


def prose(value: str) -> str:
    # Keep page-derived text out of Markdown syntax, raw HTML and automatic links.
    return re.sub(r"[&<>\\`*_\[\]|#~:@]|(?i:(?<=www)\.)", lambda m: f"&#{ord(m[0])};", " ".join(value.splitlines()))


def finding_text(value: str) -> str:
    # Keep one-line code spans copyable in the raw handoff as well as the rendered document.
    parts = re.split(r"((?<!`)`[^`\r\n]+`(?!`))", value)
    return "".join(part if i % 2 else prose(part) for i, part in enumerate(parts))


def literal(value: str) -> str:
    fence = "`" * (1 + max(map(len, re.findall(r"`+", value)), default=0))
    return f"{fence} {value} {fence}" if "`" in value else f"`{value}`"


def developer_markdown(data: dict, scores: dict) -> str:
    labels = {key: prose(value) for key, value in data["labels"].items() if isinstance(value, str)}
    lines = [
        f"# {prose(data['brand'])} — {labels['developer']}",
        "",
        f"{literal(data['url'])} · {prose(data.get('display_date', data['date']))}",
        "",
    ]
    if author := data["author"]:
        lines.extend(
            [f"{labels['author']} **{prose(author['name'])}**", "", f"{labels['contact']} <{author['email']}>.", ""]
        )
    lines += [
        prose(data["summary"]),
        "",
        f"## {labels['scope']}",
        "",
        *(f"- {literal(url)}" for url in data["urls"]),
        "",
        f"## {labels['method']}",
        "",
        prose(data["method"]),
    ]
    if data["limitations"].strip():
        lines.extend(["", f"## {labels['limitations']}", "", prose(data["limitations"])])
    for group, score in scores.items():
        result = (
            labels["unavailable"]
            if score["grade"] is None
            else f"{score['grade']} · {score['passed']}/{score['verified']} {labels['passed']}"
        )
        lines.extend(
            [
                "",
                f"## {group.upper()} — {result}",
                "",
                prose(data[group]["description"]),
                "",
                f"| ID | {labels['checks']} | {labels['evidence']} |",
                "| --- | --- | --- |",
            ]
        )
        for check in data[group]["checks"]:
            lines.append(
                f"| {literal(check['id'])} | **{labels[check['status']]}** · {prose(check['label'])} | {prose(check['evidence'])} |"
            )
    if data["findings"]:
        lines.extend(["", f"## {labels['findings']}"])
    for finding in data["findings"]:
        lines.extend(
            [
                "",
                f"### {prose(finding['priority'])} · {literal(finding['id'])} — {prose(finding['title'])}",
                "",
                *(f"- {literal(url)}" for url in finding["urls"]),
            ]
        )
        for key in ("evidence", "impact", "fix", "retest"):
            lines.extend(["", f"**{labels[key]}**", "", finding_text(finding[key])])
    return "\n".join(lines) + "\n"


def report_names(data: dict) -> tuple[str, str, str]:
    host = urlsplit(data["url"]).hostname or ""
    # Keep path separators out of filenames and leave room for the suffix on long domains.
    site = re.sub(r"[^a-z0-9.-]+", "-", host.encode("idna").decode("ascii").lower()).strip(".-")[:200]
    if not site:
        raise ValueError("Expected a site hostname for the report filenames")
    audit_date = date.fromisoformat(data["date"])
    stem = f"{site}-Audit-SEO-GEO-{audit_date}"
    audience = "Tehnic" if is_romanian(data["language"]) else "Developer"
    return f"seo-geo-{site}-{audit_date}-", f"{stem}.pdf", f"{stem}-{audience}.md"


def report_files(directory: Path) -> tuple[Path, Path]:
    pdfs = [
        file
        for file in directory.iterdir()
        if file.name == "seo-aeo.pdf"
        or re.fullmatch(r"[a-z0-9.-]+-Audit-SEO-(?:GEO|AEO)-\d{4}-\d{2}-\d{2}\.pdf", file.name)
    ]
    if len(pdfs) != 1:
        raise ValueError("Expected exactly one audit PDF in the report directory")
    pdf = pdfs[0]
    if pdf.name == "seo-aeo.pdf":
        return pdf, directory / "developer.md"
    candidates = [directory / f"{pdf.stem}-{suffix}.md" for suffix in ("Tehnic", "Developer")]
    matches = [file for file in candidates if file.exists()]
    if len(matches) != 1:
        raise ValueError("Expected exactly one technical report matching the audit PDF")
    return pdf, matches[0]


def build(audit: Path, logo: Path | None) -> Path:
    data = json.loads(audit.read_text(encoding="utf-8"))
    scores = validate_and_score(data)
    directory_prefix, pdf_name, markdown_name = report_names(data)
    if not logo and not data["limitations"].strip():
        raise ValueError("Document the missing logo in limitations or pass --logo")
    png = logo_png(logo) if logo else None
    from report_pdf import render_pdf

    pdf = render_pdf(data, scores, png)
    markdown = developer_markdown(data, scores)
    root = Path(tempfile.gettempdir()).resolve()
    if any((folder / ".git").exists() for folder in (root, *root.parents)):
        raise ValueError("Set TMPDIR to a temporary directory outside a Git checkout")
    directory = Path(tempfile.mkdtemp(prefix=directory_prefix, dir=root))
    try:
        (directory / pdf_name).write_bytes(pdf)
        (directory / markdown_name).write_text(markdown, encoding="utf-8")
    except OSError:
        shutil.rmtree(directory)
        raise
    return directory


def copy_text(text: str) -> None:
    if not text.strip():
        raise ValueError("Expected a nonempty message")
    pairs = [
        (["pbcopy"], ["pbpaste"]),
        (["wl-copy"], ["wl-paste", "--no-newline"]),
        (["xclip", "-selection", "clipboard"], ["xclip", "-selection", "clipboard", "-o"]),
    ]
    for write, read in pairs:
        if shutil.which(write[0]) and shutil.which(read[0]):
            payload = text.encode()
            subprocess.run(
                write, input=payload, check=True, timeout=5, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL
            )
            result = subprocess.run(read, check=True, timeout=5, capture_output=True)
            if result.stdout != payload:
                raise ValueError("Clipboard verification failed")
            return
    raise ValueError("Clipboard unavailable (requires pbcopy/pbpaste, wl-copy/wl-paste or xclip)")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    create = commands.add_parser("build")
    create.add_argument("audit", type=Path)
    create.add_argument("--logo", type=Path)
    for name, description in (
        ("copy", "Copy each report path separately"),
        ("deliver", "Copy each report path separately and open the PDF on macOS"),
    ):
        delivery = commands.add_parser(name, help=description)
        delivery.add_argument("directory", type=Path)
        delivery.add_argument("--message", help="Copy this message after the PDF and Markdown paths")
    args = parser.parse_args()
    try:
        if args.command == "build":
            # The macOS loader needs the Homebrew library path at process startup.
            if sys.platform == "darwin" and not os.getenv("DYLD_FALLBACK_LIBRARY_PATH"):
                env = {**os.environ, "DYLD_FALLBACK_LIBRARY_PATH": "/opt/homebrew/lib:/usr/local/lib:/usr/lib"}
                os.execve(sys.executable, [sys.executable, *sys.argv], env)
            directory = build(args.audit, args.logo)
        else:
            directory = args.directory.resolve()
        files = report_files(directory)
        for file in files:
            if file.is_symlink() or not file.is_file() or not file.stat().st_size:
                raise ValueError(f"Expected a nonempty regular file: {file}")
        print(*files, sep="\n", flush=True)
    except (ValueError, TypeError, OSError, subprocess.SubprocessError) as error:
        print(f"{args.command} failed: {error}", file=sys.stderr)
        return 1
    if args.command == "build":
        return 0

    entries = [("PDF path", str(files[0])), ("Markdown path", str(files[1]))]
    if args.message is not None:
        entries.append(("owner message", args.message))
        print(args.message, flush=True)
    failed = False
    for index, (label, text) in enumerate(entries):
        if index:
            # Give clipboard history tools time to capture the previous entry.
            sleep(1)
        try:
            copy_text(text)
        except (ValueError, OSError, subprocess.SubprocessError) as error:
            print(f"copy failed for {label}: {error}", file=sys.stderr)
            failed = True
    if args.command == "deliver" and sys.platform == "darwin":
        try:
            subprocess.run(["/usr/bin/open", files[0]], check=True, timeout=10)
        except (OSError, subprocess.SubprocessError) as error:
            print(f"open PDF failed: {error}", file=sys.stderr)
            failed = True
    return int(failed)


if __name__ == "__main__":
    sys.exit(main())
