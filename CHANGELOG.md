## v0.2.2 (2026-12-22)

### Fix

- build the Linux NIF and C library for older systems

## v0.2.1 (2026-12-21)

## v0.2.0 (2026-12-21)

### Feat

- **zenuml**: port ZenUML diagrams from mermaid 13.0.0
- **diagrams**: port the mermaid 13.0.0 diagram changes
- **core**: port mermaid 13.0.0 core

### Fix

- **fuzz**: pin the image target's width, not its scale
- **elixir**: build the musl NIFs without a static C runtime
- **elixir**: mount the repository into cross's container for the NIF builds

## v0.1.0 (2026-12-17)

### Feat

- **zenuml**: port ZenUML diagrams from Mermaid 13.0.0-beta.6
- **diagrams**: port the mermaid 13.0.0-beta.6 diagram changes
- **core**: port mermaid 13.0.0-beta.6 core
- **json**: port YAML diagrams from Mermaid 13.0.0-beta.5
- **json**: port JSON diagrams from Mermaid 13.0.0-beta.5
- **facade**: read a section's markdownAlwaysOn from the options
- **cynefin**: read item and transition labels by the label rule
- **treemap**: read labels by the label rule
- **pie**: port the beta.5 pie changes
- **railroad**: port the beta.5 railroad changes
- **ishikawa**: read labels by the beta.5 label rule
- **journey**: port the beta.5 journey changes
- **packet**: port the beta.5 packet changes
- **timeline**: port the beta.5 timeline changes
- **wardley**: port the beta.5 wardley changes
- **quadrant**: port the beta.5 quadrant changes
- **radar**: port the beta.5 radar changes
- **sankey**: port the beta.5 sankey changes
- **core**: port the beta.5 swimlane layout changes
- **gitgraph**: port the beta.5 gitGraph changes
- **gantt**: port the beta.5 gantt changes
- **eventmodeling**: port the beta.5 eventmodeling changes
- **mindmap**: port the beta.5 mindmap changes
- **xychart**: port the beta.5 xychart changes
- **requirement**: port the beta.5 requirement changes
- **kanban**: port the beta.5 kanban changes
- **treeview**: port the beta.5 treeView changes
- **agentflow**: port the beta.5 agentflow changes
- **usecase**: port the beta.5 usecase changes
- **venn**: port the beta.5 venn changes
- **c4**: port the beta.5 C4 changes
- **block**: port the beta.5 block changes
- **architecture**: port the beta.5 architecture changes
- **class**: port the beta.5 class diagram changes

### Fix

- **lsp**: read Windows file URIs as native paths and test naiad lsp there
- **cli**: run on 8 MiB stacks and test naiad check on Windows
- iterate fixed-size chunks with as_chunks
- **facade**: give option warnings the same HTML labels hint a render gives
- keep entity names core cannot decode as written (D561)
- **flowchart**: check a class's styles once
- **block**: give the label warnings before the text output's own
- **treeview**: give the label warnings in text output and before the render's
- **pie**: read tokens as v12's lexer did, entities decoded
- **er**: warn about label markdown before the spacing options
- **agentflow**: read labels by the label rule and check class styles once
- read front-matter titles by the label rule
- **core**: keep a label's x, y and anchor where the caller's attributes put them
- **facade**: hint the HTML labels plugin in flat SVG and image warnings too
- **core**: read character references without a semicolon as HTML does

### Refactor

- **core**: share the ellipsis truncation of shared/text/ellipsis
