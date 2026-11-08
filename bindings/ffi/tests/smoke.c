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

    assert(strcmp(naiad_detect("graph TD\n A-->B"), "flowchart") == 0);
    assert(naiad_detect("nope") == NULL);
    printf("naiad %s (mermaid %s): ok\n", naiad_version(), naiad_upstream_mermaid_version());
    return 0;
}
