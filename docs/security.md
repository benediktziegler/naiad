# Security

The integrator's `securityLevel` and `linkSchemes` decide which URLs a diagram may link to,
as in Mermaid v13. Under `"strict"`, the default, links may use `http`, `https` and `mailto`
(or the schemes `linkSchemes` lists instead, in lowercase) and images `http`, `https` or
raster data URLs; under `"stricter"` only relative links and images (and raster data URLs).
`"loose"` acts as `"strict"`; Mermaid v12's `antiscript` and `sandbox`, the retired
`"default"`, and any other value, act as `"strict"` with a `SECURITY_LEVEL` warning. A refused URL is dropped with a `URL_REFUSED` warning. Diagram text
cannot set either key.

```sh
naiad render diagram.mmd --options '{"securityLevel":"stricter"}'
naiad render diagram.mmd --options '{"linkSchemes":["https","jira"]}'
```
