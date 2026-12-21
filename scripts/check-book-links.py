#!/usr/bin/env python3
"""Checks internal links in the built mdBook (book/build): target pages and #anchors must exist.
Links that leave docs/ (to crate sources, templates, TASKS.md) are reported separately, because
mdBook does not copy those files (KNOWN_LIMITATIONS.md); they are checked against the repository."""
import html.parser, os, sys, urllib.parse

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BUILD = os.path.join(ROOT, "book", "build")

class P(html.parser.HTMLParser):
    def __init__(self):
        super().__init__(); self.ids = set(); self.links = []
    def handle_starttag(self, tag, attrs):
        a = dict(attrs)
        if "id" in a: self.ids.add(a["id"])
        if tag == "a" and "href" in a: self.links.append(a["href"])

pages = {}
for d, _, files in os.walk(BUILD):
    for f in files:
        if f.endswith(".html"):
            p = P(); p.feed(open(os.path.join(d, f), encoding="utf-8").read())
            pages[os.path.relpath(os.path.join(d, f), BUILD)] = p

broken, outside_missing, checked = [], [], 0
for page, p in pages.items():
    if page in ("print.html", "404.html", "toc.html"): continue
    for href in p.links:
        u = urllib.parse.urlparse(href)
        if u.scheme or href.startswith("//") or href.startswith("mailto:"): continue
        checked += 1
        target = os.path.normpath(os.path.join(os.path.dirname(page), urllib.parse.unquote(u.path))) if u.path else page
        if target in pages:
            if u.fragment and u.fragment not in pages[target].ids:
                broken.append(f"{page}: #{u.fragment} not found in {target}")
        elif os.path.exists(os.path.join(BUILD, target)):
            pass
        else:
            # Outside the book: resolve against docs/ in the repository.
            src_dir = os.path.join(ROOT, "docs", os.path.dirname(page))
            repo_target = os.path.normpath(os.path.join(src_dir, urllib.parse.unquote(u.path)))
            if not os.path.exists(repo_target):
                md = repo_target[:-5] + ".md" if repo_target.endswith(".html") else None
                if not (md and os.path.exists(md)):
                    outside_missing.append(f"{page}: {href}")
print(f"checked {checked} internal links in {len(pages)} pages")
for b in broken + outside_missing: print("BROKEN", b)
sys.exit(1 if broken or outside_missing else 0)
