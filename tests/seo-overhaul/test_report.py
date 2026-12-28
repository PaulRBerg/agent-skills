# /// script
# requires-python = ">=3.14"
# dependencies = ["pillow==13.0.0"]
# ///

import io
import json
import sys
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path
from unittest.mock import Mock, call, patch

from PIL import Image

SKILL = Path(__file__).resolve().parents[2] / "skills/seo-overhaul"
AUDIT = SKILL / "examples/audit.ro.json"
sys.path.insert(0, str(SKILL / "scripts"))
import report
import report_pdf


class ReportTests(unittest.TestCase):
    def setUp(self):
        self.data = json.loads(AUDIT.read_text(encoding="utf-8"))
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()

    def test_scoring_and_localized_markdown(self):
        scores = report.validate_and_score(self.data)
        self.assertEqual(scores["seo"], {"passed": 4, "verified": 5, "grade": "8/10"})
        self.assertEqual(scores["geo"], {"passed": 3, "verified": 4, "grade": "7,5/10"})
        markdown = report.developer_markdown(self.data, scores)
        for text in (
            "Recomandari pentru dezvoltatori",
            "8 octombrie 2026",
            "Raport realizat de **Ana Popescu**",
            "Pentru intrebari sau feedback, scrieti la <ana@example.com>.",
            "SEO — 8/10 · 4/5 criterii indeplinite",
            "GEO — 7,5/10 · 3/4 criterii indeplinite",
            "GEO (Generative Engine Optimization) evalueaza cat de pregatit este site-ul pentru cautarea cu AI.",
            "Mentiunile si citarile efective nu intra in nota.",
            "Neverificat",
            "Cum verificati rezultatul",
            "`pages.unique-titles`",
            "`https://atelier.example/curs`",
        ):
            self.assertIn(text, markdown)
        self.assertNotIn("2026-10-08", markdown)

    def test_legacy_audit(self):
        expected = report.validate_and_score(self.data)
        markdown = report.developer_markdown(self.data, expected)
        self.data["aeo"] = self.data.pop("geo")
        scores = report.validate_and_score(self.data)
        self.assertEqual(scores, expected)
        self.assertEqual(report.developer_markdown(self.data, scores), markdown)
        self.data["aeo"] = self.data["geo"]
        with self.assertRaisesRegex(ValueError, "both geo and aeo"):
            report.validate_and_score(self.data)

    def test_display_dates(self):
        for language, display_date in (("en-GB", "8 October 2026"), ("en-US", "October 8, 2026")):
            with self.subTest(language=language):
                self.data.update(language=language, display_date=display_date)
                markdown = report.developer_markdown(self.data, report.validate_and_score(self.data))
                self.assertIn(display_date, markdown)
                self.assertNotIn("2026-10-08", markdown)
        self.data["display_date"] = ""
        with self.assertRaisesRegex(ValueError, "display_date"):
            report.validate_and_score(self.data)
        del self.data["display_date"]
        markdown = report.developer_markdown(self.data, report.validate_and_score(self.data))
        self.assertIn("2026-10-08", markdown)

    def test_grades_out_of_ten(self):
        self.data["language"] = "en-US"
        for passed, verified, grade in (
            (0, 5, "0/10"),
            (2, 5, "4/10"),
            (3, 5, "6/10"),
            (5, 5, "10/10"),
            (2, 3, "6.7/10"),
        ):
            with self.subTest(passed=passed, verified=verified):
                for i, check in enumerate(self.data["seo"]["checks"]):
                    check["status"] = "pass" if i < passed else "fail" if i < verified else "unverified"
                self.assertEqual(report.validate_and_score(self.data)["seo"]["grade"], grade)

    def test_author_contact(self):
        self.data["author"]["email"] = "ana@example.com> <https://example.com"
        with self.assertRaisesRegex(ValueError, "email"):
            report.validate_and_score(self.data)
        self.data["author"] = None
        self.assertEqual(report_pdf._byline(self.data), "")
        markdown = report.developer_markdown(self.data, report.validate_and_score(self.data))
        self.assertNotIn("Raport realizat de", markdown)
        self.assertNotIn("feedback", markdown)
        del self.data["author"]
        with self.assertRaisesRegex(ValueError, "author"):
            report.validate_and_score(self.data)

    def test_pdf_author_contacts(self):
        markdown = report.developer_markdown(self.data, report.validate_and_score(self.data))
        self.assertNotIn(self.data["author"]["phone"], markdown)
        name, email, phone = report_pdf._byline(self.data).split("&emsp;•&emsp;")
        self.assertIn("Raport realizat de <strong>Ana Popescu</strong>", name)
        self.assertIn('href="mailto:ana@example.com">ana@example.com</a>', email)
        self.assertIn('href="tel:+40000000000">+40 000 000 000</a>', phone)
        self.data["author"]["phone"] = "123;ext=456"
        with self.assertRaisesRegex(ValueError, "phone"):
            report.validate_and_score(self.data)
        self.data["author"]["phone"] = None
        report.validate_and_score(self.data)
        byline = report_pdf._byline(self.data)
        self.assertEqual(byline.count("•"), 1)
        self.assertNotIn("tel:", byline)
        del self.data["author"]["phone"]
        report.validate_and_score(self.data)
        self.assertEqual(report_pdf._byline(self.data), byline)

    def test_pdf_geo_explainer(self):
        scores = report.validate_and_score(self.data)
        phrase = "cat de usor gaseste si intelege AI-ul informatiile de pe site"
        self.assertIn(f"({phrase})", report_pdf._score("geo", self.data, scores["geo"]))
        self.assertNotIn(phrase, report_pdf._score("seo", self.data, scores["seo"]))
        self.data["language"] = "en-GB"
        self.data["geo"]["explainer"] = "how easily AI can find & understand your site"
        heading = report_pdf._score("geo", self.data, scores["geo"])
        self.assertIn("(how easily AI can find &amp; understand your site)", heading)
        self.assertNotIn(phrase, heading)
        self.data["geo"]["explainer"] = " "
        with self.assertRaisesRegex(ValueError, "explainer"):
            report.validate_and_score(self.data)

    def test_no_verified_checks(self):
        for check in self.data["geo"]["checks"][1:]:
            check["status"] = "na"
        scores = report.validate_and_score(self.data)
        self.assertEqual(scores["geo"], {"passed": 0, "verified": 0, "grade": None})
        self.assertIn(self.data["geo"]["explainer"], report_pdf._score("geo", self.data, scores["geo"]))
        self.assertIn("GEO — Nota indisponibila", report.developer_markdown(self.data, scores))

    def test_bad_check(self):
        for key, value in (("id", "links"), ("status", "unknown"), ("evidence", "")):
            with (
                self.subTest(key=key),
                patch.dict(self.data["seo"]["checks"][0], {key: value}),
                self.assertRaises(ValueError),
            ):
                report.validate_and_score(self.data)

    def test_inert_page_content(self):
        self.data["findings"][0]["evidence"] = "<img src=x> ![foo](https://evil.example/)\n```"
        self.data["seo"]["checks"][0]["label"] = "a|b"
        markdown = report.developer_markdown(self.data, report.validate_and_score(self.data))
        for text in ("<img", "![", "https://evil", "```", "a|b"):
            self.assertNotIn(text, markdown)

    def test_copyable_code_in_findings(self):
        command = '`curl -H "Accept: text/markdown" "https://atelier.example/curs?a=1&b=2"`'
        self.data["findings"][0]["retest"] = f"Rulati {command} si verificati `a   b`. <img src=x>"
        markdown = report.developer_markdown(self.data, report.validate_and_score(self.data))
        self.assertIn(f"Rulati {command} si verificati `a   b`.", markdown)
        self.assertIn("`<title>Curs de ceramica | Atelier de lut</title>`", markdown)
        self.assertNotIn("<img", markdown)

    def test_logo(self):
        logo = self.root / "logo.png"
        Image.new("RGB", (10, 10)).save(logo, icc_profile=b"profile")
        with Image.open(io.BytesIO(report.logo_png(logo))) as normalized:
            self.assertNotIn("icc_profile", normalized.info)
            self.assertEqual(normalized.mode, "RGBA")
        logo.write_text("<svg/>")
        with self.assertRaises(ValueError):
            report.logo_png(logo)
        Image.new("L", (2001, 2000)).save(logo)
        with self.assertRaises(ValueError):
            report.logo_png(logo)

    def test_build(self):
        renderer = Mock()
        renderer.render_pdf.return_value = b"%PDF-"
        with (
            patch.dict(sys.modules, report_pdf=renderer),
            patch.object(tempfile, "gettempdir", return_value=str(self.root)),
        ):
            first = report.build(AUDIT, None)
            second = report.build(AUDIT, None)
            self.assertNotEqual(first, second)
            self.assertEqual(first.parent, self.root)
            self.assertRegex(first.name, r"^seo-geo-atelier\.example-2026-10-08-.+$")
            pdf = first / "atelier.example-Audit-SEO-GEO-2026-10-08.pdf"
            markdown = first / "atelier.example-Audit-SEO-GEO-2026-10-08-Tehnic.md"
            self.assertEqual(set(first.iterdir()), {pdf, markdown})
            self.assertEqual(report.report_files(first), (pdf, markdown))
            self.assertEqual(pdf.read_bytes(), b"%PDF-")
            self.assertIn("GEO — 7,5/10", markdown.read_text())
            self.data["limitations"] = ""
            audit = self.root / "input.json"
            audit.write_text(json.dumps(self.data))
            with self.assertRaisesRegex(ValueError, "logo"):
                report.build(audit, None)

    def test_report_names_use_only_hostname(self):
        self.data.update(url="https://Shop.Example:8443/path?q=private#section", language="en-US")
        prefix, pdf, markdown = report.report_names(self.data)
        self.assertEqual(prefix, "seo-geo-shop.example-2026-10-08-")
        self.assertEqual(pdf, "shop.example-Audit-SEO-GEO-2026-10-08.pdf")
        self.assertEqual(markdown, "shop.example-Audit-SEO-GEO-2026-10-08-Developer.md")
        for name in (pdf, markdown):
            (self.root / name).touch()
        self.assertEqual(report.report_files(self.root), (self.root / pdf, self.root / markdown))

    def test_mismatched_and_ambiguous_reports(self):
        _, pdf, markdown = report.report_names(self.data)
        (self.root / pdf).touch()
        (self.root / markdown.replace("atelier", "other")).touch()
        with self.assertRaisesRegex(ValueError, "technical report"):
            report.report_files(self.root)
        (self.root / markdown).touch()
        (self.root / pdf.replace("atelier", "other")).touch()
        with self.assertRaisesRegex(ValueError, "audit PDF"):
            report.report_files(self.root)

    def test_legacy_dated_reports(self):
        _, pdf_name, markdown_name = report.report_names(self.data)
        pdf = self.root / pdf_name.replace("SEO-GEO", "SEO-AEO")
        markdown = self.root / markdown_name.replace("SEO-GEO", "SEO-AEO")
        pdf.touch()
        markdown.touch()
        self.assertEqual(report.report_files(self.root), (pdf, markdown))
        (self.root / pdf_name).touch()
        with self.assertRaisesRegex(ValueError, "audit PDF"):
            report.report_files(self.root)

    def test_deliver(self):
        _, pdf_name, markdown_name = report.report_names(self.data)
        pdf, markdown = self.root / pdf_name, self.root / markdown_name
        pdf.write_bytes(b"%PDF-")
        markdown.write_text("# Audit")
        message = "Salut! Am verificat SEO si ti-am pregatit un PDF si un raport tehnic."
        self.enterContext(patch.object(sys, "argv", ["report.py", "deliver", str(self.root), "--message", message]))
        copy = self.enterContext(patch.object(report, "copy_text"))
        pause = self.enterContext(patch.object(report, "sleep"))
        run = self.enterContext(patch.object(report.subprocess, "run"))
        for platform, failure in (("linux", None), ("darwin", None), ("darwin", "copy"), ("darwin", "open PDF")):
            with (
                self.subTest(platform=platform, failure=failure),
                patch.object(sys, "platform", platform),
                redirect_stdout(io.StringIO()) as out,
                redirect_stderr(io.StringIO()) as err,
            ):
                copy.reset_mock()
                pause.reset_mock()
                run.reset_mock()
                copy.side_effect = [ValueError("clipboard unavailable"), None, None] if failure == "copy" else None
                run.side_effect = OSError("no viewer") if failure == "open PDF" else None
                self.assertEqual(report.main(), int(bool(failure)))
                self.assertEqual(out.getvalue(), f"{pdf}\n{markdown}\n{message}\n")
                self.assertEqual(copy.call_args_list, [call(str(pdf)), call(str(markdown)), call(message)])
                self.assertEqual(pause.call_args_list, [call(1), call(1)])
                if platform == "darwin":
                    run.assert_called_once_with(["/usr/bin/open", pdf], check=True, timeout=10)
                else:
                    run.assert_not_called()
                if failure:
                    self.assertIn(f"{failure} failed", err.getvalue())
                if failure == "copy":
                    self.assertIn("PDF path", err.getvalue())

    def test_copy_legacy_reports(self):
        pdf = self.root / "seo-aeo.pdf"
        markdown = self.root / "developer.md"
        pdf.write_bytes(b"%PDF-")
        paths = f"{pdf}\n{markdown}"
        message = "Salut! Ti-am pregatit un rezumat al auditului SEO si un raport tehnic."
        argv = ["report.py", "copy", str(self.root)]
        pause = self.enterContext(patch.object(report, "sleep"))
        run = self.enterContext(patch.object(report.subprocess, "run"))
        which = self.enterContext(patch.object(report.shutil, "which"))
        with patch.object(sys, "argv", argv), redirect_stderr(io.StringIO()):
            self.assertEqual(report.main(), 1)
        run.assert_not_called()
        markdown.write_text("# Audit")
        with patch.object(sys, "argv", argv), patch.object(report, "copy_text") as copy, redirect_stdout(io.StringIO()):
            self.assertEqual(report.main(), 0)
            self.assertEqual(copy.call_args_list, [call(str(pdf)), call(str(markdown))])
            pause.assert_called_once_with(1)
        self.enterContext(patch.object(sys, "argv", [*argv, "--message", message]))
        for installed, readback, expected in ((True, message.encode(), 0), (True, b"private", 1), (False, None, 1)):
            with (
                self.subTest(installed=installed, expected=expected),
                redirect_stdout(io.StringIO()) as out,
                redirect_stderr(io.StringIO()) as err,
            ):
                run.reset_mock()
                which.return_value = installed
                run.side_effect = [
                    None,
                    Mock(stdout=bytes(pdf)),
                    None,
                    Mock(stdout=bytes(markdown)),
                    None,
                    Mock(stdout=readback),
                ]
                self.assertEqual(report.main(), expected)
                self.assertEqual(out.getvalue(), f"{paths}\n{message}\n")
                self.assertNotIn("private", err.getvalue())
                self.assertEqual(bool(err.getvalue()), bool(expected))
                if installed:
                    self.assertEqual([c.args[0] for c in run.call_args_list], [["pbcopy"], ["pbpaste"]] * 3)
                    self.assertEqual(
                        [c.kwargs["input"] for c in run.call_args_list[::2]],
                        [bytes(pdf), bytes(markdown), message.encode()],
                    )
                else:
                    run.assert_not_called()


if __name__ == "__main__":
    unittest.main()
