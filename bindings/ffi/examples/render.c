/*
 * Renders a diagram from standard input to SVG on standard output with the naiad C ABI.
 *
 *   cargo build --release -p naiad-ffi
 *   cc bindings/ffi/examples/render.c -Ibindings/ffi/include target/release/libnaiad_ffi.a \
 *      -lpthread -ldl -lm -o naiad-render
 *   ./naiad-render < diagram.mmd > diagram.svg
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "naiad.h"

int main(int argc, char **argv) {
    const char *options = argc > 1 ? argv[1] : NULL; /* e.g. '{"pie":{"legendPosition":"top"}}' */

    size_t len = 0, cap = 4096;
    char *source = malloc(cap);
    size_t n;
    while (source && (n = fread(source + len, 1, cap - len - 1, stdin)) > 0) {
        len += n;
        if (cap - len < 2) source = realloc(source, cap *= 2);
    }
    if (!source) return 2;
    source[len] = '\0';

    char *out = NULL;
    int code = naiad_render(source, options, &out);
    if (code == NAIAD_OK) {
        puts(out);
    } else {
        fprintf(stderr, "naiad (%s): %s\n", naiad_version(), out);
    }
    naiad_string_free(out);
    free(source);
    return code == NAIAD_OK ? 0 : 1;
}
