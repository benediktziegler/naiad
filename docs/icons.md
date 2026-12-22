# Icons

Mermaid v13 draws icons through its icons extension (`@mermaid-js/plugin-icons`) and the icon
packs an integrator registers. naiad has the extension built in: the root option `iconPacks`
takes the packs, `[{ "name": "fa", "icons": <the pack's Iconify JSON> }]`, and turns it on
(even an empty list does). Icons in labels (`fa:fa-car`, in every diagram) and the icon shapes
of flowchart (`@{ icon: "fa:car" }`), architecture, mindmap (`::icon(fa fa-car)`) and treeView
then draw the packs' glyphs, byte for byte as Mermaid does with the same packs; icons it cannot
draw warn `ICON_NOT_RENDERED`, and icons drawn without the parts the SVG allow-list refuses
(gradients, scripts, …) warn `ICON_SIMPLIFIED`. Without `iconPacks`, naiad draws what Mermaid
draws without the extension: icons in labels are shown as written. Diagram text cannot set the
option, and naiad never loads packs itself.

```sh
# options.json: {"iconPacks": [{"name": "logos", "icons": <@iconify-json/logos's icons.json>}]}
naiad render diagram.mmd --options @options.json
```
