#!/usr/bin/env python3
"""Embed the compiled release WASM binary into a single self-contained HTML file."""

import base64
import pathlib

ROOT = pathlib.Path(__file__).resolve().parent.parent
WASM_PATH = ROOT / "target" / "wasm32-unknown-unknown" / "release" / "veil_ligerito_wasm.wasm"
TEMPLATE_PATH = ROOT / "web" / "template.html"
OUT_PATH = ROOT / "veil-ligerito.html"


def main() -> None:
    wasm_bytes = WASM_PATH.read_bytes()
    b64 = base64.b64encode(wasm_bytes).decode("ascii")
    html = TEMPLATE_PATH.read_text(encoding="utf-8")
    assert "__WASM_BASE64__" in html, "placeholder missing in template.html"
    out_html = html.replace("__WASM_BASE64__", b64, 1)
    OUT_PATH.write_text(out_html, encoding="utf-8")
    print(f"Wrote {OUT_PATH} ({len(out_html):,} bytes; embedded WASM = {len(wasm_bytes):,} bytes)")


if __name__ == "__main__":
    main()
