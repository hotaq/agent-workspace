"""Writes one self-contained HTML per direction, so it opens with a double click. python3 standalone.py <out dir>"""
import base64, pathlib, re, sys
here = pathlib.Path(__file__).parent; styles = here / "../../../../web/src/styles"
def css(p):
    font = lambda m: f"url(data:font/woff2;base64,{base64.b64encode((p.parent / m[1]).read_bytes()).decode()})" if (p.parent / m[1]).is_file() else m[0]
    return re.sub(r"url\([\"']?([^\"')]+)[\"']?\)", font, p.read_text())
sheet = "\n".join(css(p.resolve()) for p in (styles / "tokens.css", styles / "app.css", here / "links.css"))
for d in "abc":
    html = f'<!doctype html><html lang="en" data-d="{d}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>Links, direction {d.upper()} (mock)</title><style>{sheet}</style></head><body><div id="root"></div><script>{(here / "links.js").read_text()}</script></body></html>'
    (pathlib.Path(sys.argv[1]) / f"links-{d}.html").write_text(html)
