"""Render a localized executive audit from validated report data."""

from base64 import b64encode
from html import escape
from unicodedata import bidirectional

_STYLE = """
@page { size: A4; margin: 15mm 17mm; }
body {
  margin: 0; color: #17283e; overflow-wrap: anywhere;
  font: 10.5pt/1.35 "Avenir Next", "DejaVu Sans", sans-serif;
}
p, h1, h2, h3 { margin: 0; }
header, .heading, .scores, article { display: flex; align-items: center; gap: 5mm; }
header { border-bottom: 1pt solid; padding-bottom: 4mm; justify-content: space-between; }
header img { display: block; width: 62mm; height: 12mm; object-fit: contain; object-position: left; }
[dir=rtl] header img { object-position: right; }
header strong { font-size: 15pt; }
.site { color: #46596f; font-size: 9pt; text-align: right; max-width: 58%; }
[dir=rtl] .site { text-align: left; }
.site div { color: #162840; font-weight: bold; }
h1 { margin: 7mm 0 2mm; font: bold 25pt/1.14 Georgia, serif; }
.intro { color: #46596f; font-size: 11.5pt; }
.scores {
  margin: 6mm 0; background: #14283e; color: white; align-items: stretch;
  gap: 0; padding: 6mm 0; break-inside: avoid;
}
.score { flex: 1; min-width: 0; padding: 0 7mm; --accent: #70ebc7; }
.score + .score { --accent: #ffd08b; border-inline-start: .65pt solid #536274; }
.heading { justify-content: space-between; font-weight: bold; font-size: 15pt; min-height: 53pt; }
.heading small { display: block; font-size: 9pt; line-height: 1.2; font-weight: normal; color: #d7e2ee; }
.value { flex: none; font-size: 26pt; color: var(--accent); line-height: 1.1; }
.track { background: #40546a; margin: 3mm 0 2mm; }
.track div { height: 1.8mm; background: var(--accent); }
.count { font-size: 9pt; color: var(--accent); font-weight: 600; }
.score p { margin-top: 2mm; font-size: 10pt; }
.summary { font: 13pt/1.4 Georgia, serif; }
h2 { font-size: 14pt; margin: 6mm 0 2mm; break-after: avoid; }
article { border-top: .6pt solid #cbd4df; padding: 4mm 0; align-items: flex-start; break-inside: avoid; }
.number { font: italic 19pt/1.15 Georgia, serif; color: #087766; flex: 0 0 9mm; }
h3 { font-size: 11.5pt; margin-bottom: .6mm; }
article p { color: #35485e; }
footer { margin-top: 4mm; border-top: 1pt solid #14283e; padding-top: 2mm;
         font-size: 9pt; color: #46596f; break-inside: avoid; }
footer p { margin-top: 1.5mm; }
footer strong { color: #14283e; }
footer a { color: #08695b; text-decoration: none; }
.short h1 { font-size: 29pt; margin: 10mm 0 4mm; }
.short .scores { margin: 9mm 0; padding: 9mm 0; }
.short .summary { font-size: 14pt; }
.short h2 { margin: 9mm 0 3mm; }
.short article { padding: 5mm 0; }
.short footer { margin-top: 6mm; font-size: 9.5pt; }
"""


def _score(name: str, data: dict, score: dict) -> str:
    labels = data["labels"]
    heading = name.upper()
    if name == "geo":
        heading += f" <small>({escape(data['geo']['explainer'])})</small>"
    value = score["grade"] or ""
    if not score["verified"]:
        width = 0
        caption = escape(labels["unavailable"])
    else:
        width = round(100 * score["passed"] / score["verified"])
        caption = f'<span dir="ltr">{score["passed"]:d}/{score["verified"]:d}</span> {escape(labels["passed"])}'
    return f"""
      <section class="score">
        <div class="heading"><span>{heading}</span><span class="value" dir="ltr">{value}</span></div>
        <div class="track"><div style="width: {width}%"></div></div>
        <div class="count">{caption}</div>
        <p>{escape(data[name]["description"])}</p>
      </section>"""


def _byline(data: dict) -> str:
    author = data["author"]
    if author is None:
        return ""
    email = escape(author["email"])
    details = [
        f"<span>{escape(data['labels']['author'])} <strong>{escape(author['name'])}</strong></span>",
        f'<a dir="ltr" href="mailto:{email}">{email}</a>',
    ]
    if phone := author.get("phone"):
        number = phone.replace(" ", "")
        details.append(f'<a dir="ltr" href="tel:{escape(number)}">{escape(phone)}</a>')
    return "<p>" + "&emsp;•&emsp;".join(details) + "</p>"


def render_pdf(data: dict, scores: dict, logo: bytes | None) -> bytes:
    """Return an A4 PDF. Only embedded resources can be loaded."""
    from weasyprint import HTML
    from weasyprint.urls import URLFetcher

    labels = data["labels"]
    brand = escape(data["brand"])
    identity = f"<strong>{brand}</strong>"
    if logo:
        identity = f'<div><img alt="{brand}" src="data:image/png;base64,{b64encode(logo).decode()}"></div>'
    priorities = ""
    if data["priorities"]:
        priorities = f"<h2>{escape(labels['priorities'])}</h2>"
        for index, item in enumerate(data["priorities"], 1):
            priorities += f"""
              <article>
                <span class="number" dir="ltr">{index:02d}</span>
                <div><h3>{escape(item["title"])}</h3><p>{escape(item["detail"])}</p></div>
              </article>"""
    notes = "".join(
        f"<p><strong>{escape(labels[key])}</strong> &nbsp;{escape(data[key])}</p>"
        for key in ("method", "limitations")
        if data[key]
    )
    # Detect the reading direction from the localized prose, which can use different scripts for one language.
    directions = list(map(bidirectional, data["intro"] + data["summary"]))
    direction = "rtl" if directions.count("R") + directions.count("AL") > directions.count("L") else "ltr"
    title = escape(data["title"])
    html = f"""<!doctype html>
    <html lang="{escape(data["language"])}" dir="{direction}">
    <head><title>{brand} · {title}</title><style>{_STYLE}</style></head>
    <body class="{"short" if len(data["priorities"]) < 3 else ""}">
      <header>{identity}<div class="site" dir="ltr"><div>{escape(data["url"])}</div>
        <span dir="{direction}">{escape(data.get("display_date", data["date"]))}</span></div></header>
      <h1>{title}</h1>
      <p class="intro">{escape(data["intro"])}</p>
      <div class="scores">{_score("seo", data, scores["seo"])}{_score("geo", data, scores["geo"])}</div>
      <p class="summary">{escape(data["summary"])}</p>
      {priorities}
      <footer>{notes}{_byline(data)}</footer>
    </body></html>"""
    fetcher = URLFetcher(allowed_protocols=["data"], fail_on_errors=True)
    return HTML(string=html, url_fetcher=fetcher).write_pdf()
