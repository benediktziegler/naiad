# naiad for C

Render [Mermaid](https://mermaid.js.org) diagrams from C (C99 or later), C++ or any language that
can call C, as SVG, PNG, JPEG or text. This is the C interface of
[naiad](https://github.com/benediktziegler/naiad), a Rust port of **Mermaid 13** that writes the
same SVG as `mermaid@13.0.0`.

> [!NOTE]
> naiad is still young. Every diagram type Mermaid 13 ships works and is tested against
> Mermaid's own output, but functions and options may change before 1.0, so use the header and
> the library from the same release. If a diagram looks different than in Mermaid, please
> [open an issue](https://github.com/benediktziegler/naiad/issues).

## Get started

Download the archive for your platform from a
[GitHub release](https://github.com/benediktziegler/naiad/releases). It has the header in
`include/` and the static and shared libraries in `lib/`. The Linux
builds need glibc 2.35 or later (Ubuntu 22.04, Debian 12). Save this as `diagram.c`:

```c
#include <stdio.h>
#include "naiad.h"

int main(void) {
    char *out = NULL;
    int code = naiad_render("flowchart LR\n  A[Write] --> B[Render]", NULL, &out);
    fputs(out, code == NAIAD_OK ? stdout : stderr);   /* the SVG, or the error as JSON */
    naiad_string_free(out);
    return code;
}
```

On Linux, in the unpacked folder:

```sh
cc diagram.c -Iinclude lib/libnaiad_ffi.a -lpthread -ldl -lm -o diagram
./diagram > diagram.svg
```

[`examples/render.c`](https://github.com/benediktziegler/naiad/blob/main/bindings/ffi/examples/render.c)
is a complete program that reads a diagram from standard input.

To build the library yourself, run `cargo build --release -p naiad-ffi` in the repository. The
result is `target/release/libnaiad_ffi.{so,dylib,a}`, or `naiad_ffi.{dll,lib}` on Windows.

## Options

Options are a JSON string with the names of Mermaid's config, or `NULL`:

```c
naiad_render(source, "{\"theme\":\"dark\",\"flowchart\":{\"curve\":\"linear\"}}", &out);
```

[Themes](https://benediktziegler.github.io/naiad/features/themes/),
[icons](https://benediktziegler.github.io/naiad/features/icons/),
[security](https://benediktziegler.github.io/naiad/features/security/) and
[limits](https://benediktziegler.github.io/naiad/features/limits/) have their own guides. In
`limits`, `null` means no limit. The default limit on the source is 50,000 characters.

## Functions

| Function | |
| --- | --- |
| `int naiad_render(const char *source, const char *options_json, char **out)` | Renders `source`; `options_json` may be `NULL`. `*out` is the SVG or the error as JSON; free it with `naiad_string_free`. |
| `int naiad_render_with_warnings(const char *source, const char *options_json, char **out, char **warnings_out)` | `naiad_render`, plus the warnings (refused links, ignored config, unknown option keys, …) as a JSON array in `*warnings_out` on `NAIAD_OK`; free it with `naiad_string_free`. |
| `int naiad_render_flat_svg(const char *source, const char *options_json, char **out, char **warnings_out)` | `naiad_render_with_warnings`, but every theme colour is a literal value instead of a CSS variable and the root `<svg>` has a fixed size, for SVG renderers without CSS custom properties (resvg, a native UI); naiad's own output, not Mermaid's. `warnings_out` may be `NULL`. |
| `int naiad_render_ascii(const char *source, const char *options_json, char **out, char **warnings_out)` | Draws the diagram as text (see [text output](https://benediktziegler.github.io/naiad/features/text-output/) for the types that have it); `warnings_out` may be `NULL`. The `ascii` options pick plain ASCII (`{"ascii":{"charset":"ascii"}}`), more room (`"padding":"roomy"`) and a width in columns (`"maxWidth":80`). Other types fail with kind `unsupported_format`. |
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

## Linking

Linking the static library also needs the system libraries Rust's standard library uses:
`-lpthread -ldl -lm` on Linux; on Windows, the list that
`cargo rustc --release -p naiad-ffi --crate-type staticlib -- --print native-static-libs`
prints (such as `kernel32.lib ntdll.lib userenv.lib ws2_32.lib`). The shared library needs
nothing extra.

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
