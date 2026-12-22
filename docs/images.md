# Images (PNG and JPEG)

naiad also draws diagrams as PNG or JPEG images, which Mermaid leaves to the browser:
`render_image` in Rust (the `raster` feature, on by default), `render_image` in Python and
Elixir, `naiad_render_image` in C, and `naiad render -o diagram.png` (or `-f png`, `-f jpeg`)
on the command line. The WebAssembly package has `renderImage` in builds with its `raster`
feature, which is off by default to keep the package small; in a browser, draw the SVG to a
canvas instead.

```rust
let png = naiad::render_image(source, &naiad::Options::default(), naiad::ImageFormat::Png)?;
```

The SVG is drawn with [resvg](https://github.com/linebender/resvg), matching Chromium's
rendering of the same SVG to within anti-aliasing. The `raster` options set the image:

| Option | CLI flag | Default | |
| --- | --- | --- | --- |
| `scale` | `--scale` | `1` | pixels per SVG unit; `2` for high-density screens |
| `width` | `--width` | | the width in pixels, keeping the aspect ratio; wins over `scale` |
| `background` | `--background` | `white` | any CSS colour; `transparent` for a see-through PNG |
| `quality` | `--quality` | `90` | JPEG quality, 1 to 100 |

```sh
naiad render diagram.mmd -o diagram.jpg --options '{"theme":"dark","raster":{"background":"#1e1e2e","quality":85}}'
```

Text is drawn with the embedded Liberation Sans, which has Arial's metrics, the font naiad
measures text with by default, so labels fit their boxes. Other font families fall back to it
unless you add their files (`--font file.ttf`, `fonts=` in Python and Elixir, the fourth
argument in WASM, `naiad_render_image_with_fonts` in C, `render_image_with_fonts` in Rust).
`theme: "auto"` draws the light colours. Images need colours naiad can compute: give
`themeVariables` colours as hex, `rgb()`, `hsl()` or names, since the colours derived from one
it cannot read (`oklch()`, `var()`) take the theme's defaults. Nothing is fetched: images in a diagram
(`img:` nodes) are left out with a `RASTER_IMAGE_SKIPPED` warning, and any HTML labels
with `RASTER_HTML_SKIPPED`. Images larger than 16384
pixels a side or 32 megapixels are scaled down to fit, with a `RASTER_TOO_LARGE` warning.

## Flat SVG

Renderers without CSS custom properties, such as resvg, CairoSVG or a native UI, cannot draw
naiad's SVG, which paints through `var()`. The flat SVG is the one images are drawn from:
every theme colour is a literal value and the root `<svg>` has a fixed size. It is naiad's own
output, not Mermaid's, and `theme: "auto"` draws the light colours: `render_flat_svg` in Rust,
`render(..., flat=True)` in Python, `flat: true` in Elixir, `renderFlatSvg` in WASM,
`naiad_render_flat_svg` in C, and `naiad render --flat` on the command line.

```rust
let svg = naiad::render_flat_svg(source, &naiad::Options::default())?;
let tree = usvg::Tree::from_str(&svg, &usvg::Options::default())?;
```

Text is measured for Arial's metrics, as in the images: draw it with Arial or Liberation Sans
so labels fit their boxes.

Mermaid's own answer is the integrator option `output: {cssVariables: false}`, which naiad
ports byte for byte: theme colours, lengths, fonts and filters are written as values instead of
`var()`, the root declares no aliases, and `theme: "auto"` draws light. Unlike the flat SVG,
the root keeps Mermaid's `width="100%"`.

```sh
naiad render diagram.mmd --options '{"output":{"cssVariables":false}}'
```
