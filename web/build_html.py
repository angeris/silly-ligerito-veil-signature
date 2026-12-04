#!/usr/bin/env python3
"""Embed the compiled release WASM binary into a single self-contained HTML file
(written both to `veil-ligerito.html` and `docs/index.html` for GitHub Pages)."""

import base64
import pathlib

ROOT = pathlib.Path(__file__).resolve().parent.parent
WASM_PATH = ROOT / "target" / "wasm32-unknown-unknown" / "release" / "veil_ligerito_wasm.wasm"
TEMPLATE_PATH = ROOT / "web" / "template.html"
OUT_PATHS = [
    ROOT / "veil-ligerito.html",
    ROOT / "docs" / "index.html",
]


def main() -> None:
    wasm_bytes = WASM_PATH.read_bytes()
    b64 = base64.b64encode(wasm_bytes).decode("ascii")
    html = TEMPLATE_PATH.read_text(encoding="utf-8")
    assert "__WASM_BASE64__" in html, "placeholder missing in template.html"
    out_html = html.replace("__WASM_BASE64__", b64, 1)
    for out_path in OUT_PATHS:
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_text(out_html, encoding="utf-8")
        print(f"Wrote {out_path} ({len(out_html):,} bytes; embedded WASM = {len(wasm_bytes):,} bytes)")


if __name__ == "__main__":
    main()
