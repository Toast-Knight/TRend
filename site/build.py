"""Builds TRend's website into a folder of static files, ready for GitHub Pages.

    python3 site/build.py --wasm target/wasm32-unknown-unknown/release/trend_site.wasm --out site/dist

The page's code blocks are real code: a `<!-- snippet:NAME PATH -->` comment in
`web/index.html` becomes the lines of PATH between `// [snippet:NAME]` and `// [/snippet]`, and
`<!-- file:PATH -->` becomes the whole file, both with a link to them on GitHub. A missing
file or snippet stops the build, so the page cannot show code that is no longer there.
Standard library only.
"""

import argparse
import html
import re
import hashlib
import shutil
import sys
import textwrap
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WEB = Path(__file__).resolve().parent / "web"
REPOSITORY = "https://github.com/Toast-Knight/TRend/blob/main/"

KEYWORDS = {
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern",
    "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub",
    "ref", "return", "self", "Self", "static", "struct", "super", "trait", "true", "type", "unsafe",
    "use", "where", "while",
}

TOKEN = re.compile(
    r"""(?P<comment>//[^\n]*)
      |(?P<string>b?"(?:\\.|[^"\\])*")
      |(?P<char>'(?:\\.|[^'\\])')
      |(?P<number>\b\d[\d_]*(?:\.\d+)?(?:_?[a-z]\d*)?\b)
      |(?P<macro>\b[a-z_][a-z0-9_]*!)
      |(?P<word>\b[A-Za-z_][A-Za-z0-9_]*\b)
      |(?P<other>[\s\S])""",
    re.VERBOSE,
)


def highlight(source: str, toml: bool = False) -> str:
    if toml:
        out = []
        for line in source.split("\n"):
            escaped = html.escape(line)
            escaped = re.sub(r"(&quot;[^&]*&quot;)", r'<span class="s">\1</span>', escaped)
            escaped = re.sub(r"^(\[[^\]]+\])", r'<span class="t">\1</span>', escaped)
            out.append(escaped)
        return "\n".join(out)
    out = []
    tokens = list(TOKEN.finditer(source))
    for index, match in enumerate(tokens):
        kind, text = match.lastgroup, match.group()
        escaped = html.escape(text)
        if kind == "comment":
            out.append(f'<span class="c">{escaped}</span>')
        elif kind in ("string", "char"):
            out.append(f'<span class="s">{escaped}</span>')
        elif kind == "number":
            out.append(f'<span class="n">{escaped}</span>')
        elif kind == "macro":
            out.append(f'<span class="m">{escaped}</span>')
        elif kind == "word":
            following = source[match.end():match.end() + 1]
            if text in KEYWORDS:
                out.append(f'<span class="k">{escaped}</span>')
            elif text[0].isupper():
                out.append(f'<span class="t">{escaped}</span>')
            elif following == "(":
                out.append(f'<span class="f">{escaped}</span>')
            else:
                out.append(escaped)
        else:
            out.append(escaped)
    return "".join(out)


def code_block(code: str, path: str, first_line: int, last_line: int, label: str) -> str:
    link = f"{REPOSITORY}{path}#L{first_line}-L{last_line}"
    return (
        '<div class="code">'
        f'<div class="code-head"><span>{html.escape(label)} · '
        f'<a href="{link}">{html.escape(path)}</a></span>'
        '<button class="copy" type="button">Copy</button></div>'
        f"<pre><code>{highlight(code)}</code></pre></div>"
    )


def snippet(name: str, path: str) -> str:
    lines = (ROOT / path).read_text(encoding="utf-8").split("\n")
    start = next((i for i, line in enumerate(lines) if line.strip() == f"// [snippet:{name}]"), None)
    if start is None:
        sys.exit(f"snippet {name} not found in {path}")
    end = next((i for i in range(start + 1, len(lines)) if lines[i].strip() == "// [/snippet]"), None)
    if end is None:
        sys.exit(f"snippet {name} in {path} has no end")
    code = textwrap.dedent("\n".join(lines[start + 1:end])).strip("\n")
    return code_block(code, path, start + 2, end, "The code running above")


def whole_file(path: str) -> str:
    code = (ROOT / path).read_text(encoding="utf-8").rstrip("\n")
    count = code.count("\n") + 1
    return code_block(code, path, 1, count, "A whole program")


# The pages (studio.html only sends old links on to the studio inside index.html), and the
# files they load that are named with a tag of their contents.
PAGES = ("index.html", "studio.html")
STYLES = ("site.css", "studio.css")
SCRIPTS = ("gpu.js", "site.js", "studio.js")


def tag(path: Path) -> str:
    """The first eight hex digits of a file's SHA-256."""
    return hashlib.sha256(path.read_bytes()).hexdigest()[:8]


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--wasm", required=True, type=Path)
    parser.add_argument("--out", required=True, type=Path)
    arguments = parser.parse_args()
    out: Path = arguments.out
    if out.exists():
        shutil.rmtree(out)
    shutil.copytree(WEB, out)
    shutil.copy(arguments.wasm, out / "trend_site.wasm")
    size = arguments.wasm.stat().st_size
    pages = {}
    for name in PAGES:
        page = (WEB / name).read_text(encoding="utf-8")
        page = re.sub(
            r"<!-- snippet:(\S+) (\S+) -->",
            lambda match: snippet(match.group(1), match.group(2)),
            page,
        )
        page = re.sub(r"<!-- file:(\S+) -->", lambda match: whole_file(match.group(1)), page)
        page = page.replace(
            "<span data-wasm-size>WebAssembly module</span>",
            f"<span data-wasm-size>{size / 1024:.0f} KB WebAssembly module</span>",
        )
        # Cargo.toml blocks in the page are highlighted too.
        page = re.sub(
            r"(<span>Cargo\.toml</span>.*?<pre><code>)(.*?)(</code></pre>)",
            lambda match: match.group(1) + highlight(html.unescape(match.group(2)), toml=True) + match.group(3),
            page,
            flags=re.DOTALL,
        )
        pages[name] = page
    # Each file a page loads is named with a tag of its contents (`site.css?v=1a2b3c4d`), so a
    # browser holding an older copy fetches the new one rather than mixing old and new.
    wasm = f"'trend_site.wasm?v={tag(out / 'trend_site.wasm')}'"
    script = (out / "site.js").read_text(encoding="utf-8")
    if "'trend_site.wasm'" not in script:
        sys.exit("site.js does not load 'trend_site.wasm'")
    (out / "site.js").write_text(script.replace("'trend_site.wasm'", wasm), encoding="utf-8")
    for name, page in pages.items():
        for linked in STYLES + SCRIPTS:
            page = page.replace(f'"{linked}"', f'"{linked}?v={tag(out / linked)}"')
        (out / name).write_text(page, encoding="utf-8")
    # GitHub Pages: serve the files as they are.
    (out / ".nojekyll").write_text("", encoding="utf-8")
    print(f"site built in {out} ({size / 1024:.0f} KB of WebAssembly)")


if __name__ == "__main__":
    main()
