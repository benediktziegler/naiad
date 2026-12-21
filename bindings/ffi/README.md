# naiad C ABI

Render [Mermaid](https://mermaid.js.org) v13 diagrams to SVG, text, PNG or JPEG from C (C99 or later), C++ or any language with
a C FFI. This is the C interface of [naiad](https://github.com/benediktziegler/naiad), a Rust
port of Mermaid that aims for byte-identical SVG output.

> [!WARNING]
> Early days. Every diagram type Mermaid 13 ships renders as `mermaid@13.0.0` draws it: pie charts, flowcharts, sequence, class, state and ER diagrams, user journeys, timelines, quadrant charts, info, packet, sankey and Cynefin diagrams, radar charts, mindmaps, treemaps, kanban boards, git graphs, XY charts, venn diagrams, gantt charts, wardley maps, Ishikawa diagrams, event models, tree views, architecture, requirement, railroad, block, C4 (both notations), use case, agentflow, JSON and YAML, swimlane and ZenUML diagrams.

The header is [`include/naiad.h`](include/naiad.h). Prebuilt libraries for Linux, macOS and
Windows are attached to each GitHub release, or build them yourself:

```sh
cargo build --release -p naiad-ffi
# target/release/libnaiad_ffi.{so,dylib,a}, or naiad_ffi.{dll,lib} on Windows
```

```c
#include "naiad.h"

char *out = NULL;
int code = naiad_render(source, "{\"pie\":{\"legendPosition\":\"bottom\"}}", &out);
if (code == NAIAD_OK) {
    fputs(out, stdout);              /* the SVG */
} else {
    fprintf(stderr, "%s\n", out);    /* the error as JSON */
}
naiad_string_free(out);
```

| Function | |
| --- | --- |
| `int naiad_render(const char *source, const char *options_json, char **out)` | Renders `source`; `options_json` may be `NULL`. `*out` is the SVG or the error as JSON; free it with `naiad_string_free`. |
| `int naiad_render_with_warnings(const char *source, const char *options_json, char **out, char **warnings_out)` | `naiad_render`, plus the warnings (refused links, ignored config, unknown option keys, …) as a JSON array in `*warnings_out` on `NAIAD_OK`; free it with `naiad_string_free`. |
| `int naiad_render_flat_svg(const char *source, const char *options_json, char **out, char **warnings_out)` | `naiad_render_with_warnings`, but every theme colour is a literal value instead of a CSS variable and the root `<svg>` has a fixed size, for SVG renderers without CSS custom properties (resvg, a native UI); naiad's own output, not Mermaid's. `warnings_out` may be `NULL`. |
| `int naiad_render_ascii(const char *source, const char *options_json, char **out, char **warnings_out)` | Draws flowcharts, sequence diagrams, ER, info, packet, kanban and ishikawa diagrams as text in character cells, as Mermaid's `format: 'ascii'`; `warnings_out` may be `NULL`. The `ascii` options pick plain ASCII (`{"ascii":{"charset":"ascii"}}`), more room (`"padding":"roomy"`) and a width in columns (`"maxWidth":80`). Other types fail with kind `unsupported_format`. |
| `int naiad_render_image(const char *source, const char *format, const char *options_json, uint8_t **data_out, size_t *len_out, uint32_t *width_out, uint32_t *height_out, char **error_out, char **warnings_out)` | Draws the diagram as a `"png"` or `"jpeg"` image. On `NAIAD_OK`, `*data_out`/`*len_out` hold the file (free it with `naiad_bytes_free`) and the size and warnings go to the other out pointers (each may be `NULL`); otherwise `*error_out` holds the error as JSON. The `raster` options set `scale`, `width`, `background` and `quality` (`{"raster":{"scale":2}}`). |
| `int naiad_render_image_with_fonts(const char *source, const char *format, const char *options_json, const uint8_t *const *fonts, const size_t *font_lens, size_t font_count, uint8_t **data_out, size_t *len_out, uint32_t *width_out, uint32_t *height_out, char **error_out, char **warnings_out)` | `naiad_render_image` with `font_count` more font files (TrueType or OpenType, `fonts[i]` with `font_lens[i]` bytes) for families other than the built-in Liberation Sans. naiad copies them. |
| `void naiad_bytes_free(uint8_t *data, size_t len)` | Frees an image from `naiad_render_image`. |
| `const char *naiad_detect(const char *source)` | The diagram type (`"pie"`, …) or `NULL`. Static. |
| `const char *naiad_upstream_mermaid_version(void)` | The Mermaid release naiad reproduces. Static. |
| `const char *naiad_version(void)` | The naiad version. Static. |
| `void naiad_string_free(char *s)` | Frees a string from `naiad_render`. |

Return codes: `NAIAD_OK`, `NAIAD_RENDER_ERROR` (`{"kind":"parse","diagnostics":[…]}`,
`{"kind":"unknown_diagram"}`, `{"kind":"unsupported_diagram","diagram":"…"}`,
`{"kind":"unsupported_format","diagram":"…","format":"ascii"}` or
`{"kind":"internal","message":"…"}`),
`NAIAD_INVALID_ARGUMENT` (a null source or invalid UTF-8, kind `invalid_argument`, or invalid options, kind `invalid_options`) and
`NAIAD_INTERNAL_ERROR` (a bug). Strings are NUL-terminated UTF-8; diagnostic ranges are byte
offsets. All functions are thread-safe.

The options JSON takes the integrator's `limits` (`maxSourceLength`, default 50,000 UTF-16
code units of source, `maxEdges`, `maxNodes`, `maxDepth`, `maxOutputLength`,
`maxLayoutWork`) and Mermaid 12's `maxTextSize` and `maxEdges`, as in Mermaid v13; `null` is
no limit. A breach is a `parse` error with `SOURCE_LIMIT`, `EDGE_LIMIT`, … `securityLevel`
(`"strict"`, the default, or `"stricter"`) and `linkSchemes` (an array of lowercase schemes) decide which links
are kept. `"output": {"cssVariables": false}` writes theme values instead of CSS variables, as
Mermaid does. `iconPacks` (`[{ name, icons }]`, `icons` a pack's Iconify JSON) turns on Mermaid's icons
extension: icons in labels (`fa:fa-car`) and icon shapes draw the packs' glyphs.

Linking the static library also needs the system libraries Rust's standard library uses:
`-lpthread -ldl -lm` on Linux; on Windows, the list that
`cargo rustc --release -p naiad-ffi --crate-type staticlib -- --print native-static-libs`
prints (such as `kernel32.lib ntdll.lib userenv.lib ws2_32.lib`). The shared library needs
nothing extra. A complete program is in [`examples/render.c`](examples/render.c).

## Development

```sh
cargo test -p naiad-ffi            # Rust tests of the ABI, including the conformance corpus
cd bindings/ffi && cbindgen --config cbindgen.toml --output include/naiad.h   # regenerates the header
```

CI checks that the committed header matches the source and compiles `tests/smoke.c` against
the library.

## License

MIT. naiad is a port of Mermaid, Copyright (c) 2014 - 2022 Knut Sveidqvist, used under the
MIT License; see `THIRD_PARTY_NOTICES` at the repository root.
