# TRend's website

A static site with live demos: every moving picture on it is TRend itself, built for
WebAssembly, drawing into a canvas. It is published on GitHub Pages by
[`.github/workflows/pages.yml`](../.github/workflows/pages.yml) on each push to `main` that
changes it or the crates it uses.

- [`demo/`](demo/) is `trend-site`, the demos. The top of the page is a skull rendered in 3D
  by trend-3d and drawn in characters ([`demo/assets/skull/`](demo/assets/skull/)). The page opens with an intro
  drawn by TRend (`scenes/intro.rs`), and behind it runs a slow loop in black and white dither
  (`scenes/signal.rs`: drifting skulls, hatched rings, cubes and symbols), with a switch in the
  footer to turn it off. Every demo's
  colours are shown as a 256-colour terminal shows them, with a switch for full colour. The
  crate holds a `Host` per canvas (a surface, the interface
  kit's state and a scene) and the few functions the page calls. Every demo also runs natively
  in its tests (`cargo test -p trend-site`).
- [`web/`](web/) is the page: `index.html`, `site.css`, and `site.js`, which loads the module and
  draws its cells. Block, quadrant, sextant, braille and box-drawing characters are drawn as
  shapes so they line up in any font. [`web/fonts/`](web/fonts/) holds the page's two fonts,
  both under the SIL Open Font License.
- [`build.py`](build.py) puts it together. The code on the page is real: each
  `<!-- snippet:NAME PATH -->` in `index.html` becomes the lines of PATH between
  `// [snippet:NAME]` and `// [/snippet]`.

To build and look at it locally:

```text
rustup target add wasm32-unknown-unknown
cargo build --release --target wasm32-unknown-unknown -p trend-site
python3 site/build.py --wasm target/wasm32-unknown-unknown/release/trend_site.wasm --out site/dist
python3 -m http.server --directory site/dist 8000
```

Then open <http://localhost:8000>. The page needs to be served, not opened as a file, because
it fetches the WebAssembly module.
