/* A C smoke test of naiad.h and the built library: compiles, links and renders. */
#include <assert.h>
#include <stdio.h>
#include <string.h>

#include "naiad.h"

int main(void) {
    char *out = NULL;
    int code = naiad_render("pie title Pets\n  \"Dogs\" : 386\n  \"Cats\" : 85", NULL, &out);
    assert(code == NAIAD_OK);
    assert(strncmp(out, "<svg", 4) == 0);
    naiad_string_free(out);

    code = naiad_render("pie\n\"a\" : -1", "{\"id\":\"x\"}", &out);
    assert(code == NAIAD_RENDER_ERROR);
    assert(strstr(out, "PIE_NEGATIVE_VALUE") != NULL);
    naiad_string_free(out);

    char *warnings = NULL;
    code = naiad_render_ascii("flowchart LR\n  A --> B", "{\"ascii\":{\"charset\":\"ascii\"}}",
                              &out, &warnings);
    assert(code == NAIAD_OK);
    assert(strcmp(out, "+---+      +---+\n| A +----->| B |\n+---+      +---+") == 0);
    assert(strcmp(warnings, "[]") == 0);
    naiad_string_free(out);
    naiad_string_free(warnings);

    uint8_t *image = NULL;
    size_t len = 0;
    uint32_t width = 0, height = 0;
    char *error = NULL;
    code = naiad_render_image("graph TD\n A-->B", "png", "{\"raster\":{\"scale\":2}}", &image,
                              &len, &width, &height, &error, NULL);
    assert(code == NAIAD_OK && error == NULL);
    assert(len > 8 && memcmp(image, "\x89PNG", 4) == 0 && width > 0 && height > 0);
    naiad_bytes_free(image, len);

    assert(strcmp(naiad_detect("graph TD\n A-->B"), "flowchart") == 0);
    assert(naiad_detect("nope") == NULL);
    printf("naiad %s (mermaid %s): ok\n", naiad_version(), naiad_upstream_mermaid_version());
    return 0;
}
