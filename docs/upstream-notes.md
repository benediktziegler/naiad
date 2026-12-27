# Notes on upstream Mermaid v13

Read from the npm tarballs of `mermaid`, `@mermaid-js/core`, `@mermaid-js/diagram-flowchart`,
`@mermaid-js/diagram-pie` and `@mermaid-js/diagram-sequence` at `13.0.0-alpha.1` (2026-11-08). The `dist` JavaScript is
unminified, with comments, so it ports well. naiad is pinned to `13.0.0` (2026-12-16) since;
what alpha.2, alpha.3, alpha.4, beta.5, beta.6 and the stable release changed is under "Mermaid
13.0.0-alpha.2", "Mermaid 13.0.0-alpha.3", "Mermaid 13.0.0-alpha.4", "Mermaid 13.0.0-beta.5",
"Mermaid 13.0.0-beta.6" and "Mermaid 13.0.0" below.

## Pipeline

`preprocess` (front matter, directives) → the diagram's lexer and recursive-descent parser
(built on `parser-kit`) → layout → the typed SVG writer. Each diagram plugin is
`{ id, detector, parse, labels, layout, render, configDefaults }`. Pie uses its own layout
(`layoutKind: 'custom'`); graph diagrams use core's layered layout.

## Layout

Not a dagre port. `@mermaid-js/core/layout` is a layered (Sugiyama-style) layout **ported from
Pele** (https://github.com/obsidianmd/pele, commit 3a2f075, MIT, by kepano): `layered.ts`
(~2.6k lines: ranking, crossing reduction, track assignment, straightening),
`compound.ts` (~1.2k lines: subgraphs, ports) and `index.ts`. The header comment of `layered.ts`
lists the edge-routing aims in priority order. Spacing defaults are v12's (node 50, rank 50,
edge 20, padding 8).

## Text measurement

Core never touches a canvas: it measures through an injected `Measurer` (`width`, `metrics`).

- `tableMeasurer` (the Node default, and what `deterministic: true` selects) sums advance
  widths from generated tables for Trebuchet MS, Verdana and Arial, regular and bold, ASCII and
  Latin-1 only. Unknown families fall back to Arial; other characters count as the mean
  lower-case advance, or one em for CJK and emoji. naiad ports this as `TableMeasurer`, which
  is why output matches upstream byte for byte on every platform.
- `canvasMeasurer` (in `mermaid`, browser only) uses `measureText`.
- Labels are laid out by `text/label.ts` (based on Pele): `<br>` and newlines, an HTML
  subset, character references, markdown strings, greedy wrapping and inline boxes.

## Theme

In alpha.1 the default theme was `redux-color`, with font `"Recursive Variable", arial,
sans-serif` (measured as Arial). Since beta.6 (see below) it is `default`, of the new `indigo`
family, with font `Arimo, Arial, "Liberation Sans", Helvetica, sans-serif` (measured with
Arimo's widths, which are Arial's). Colours are drawn as short aliases (`var(--_pi1)`) that the root `<svg>`
declares as `--_pi1:var(--mermaid-pie1,#f4a8ff)`, so pages can restyle diagrams with
`--mermaid-*` CSS variables. 13.0.0 ships thirteen themes: default, dark, redux-color, redux,
redux-dark, redux-dark-color, classic, classic-dark, forest, neutral, base, neo and neo-dark
(`registry.ts`), plus `auto`.

- A theme is data (`ThemeSpec`): base colours, shape tokens (paddings, arrowheads, sequence
  and timeline geometry), values v12 hard-codes, rules over the shared `LIGHT_RULES` or
  `DARK_RULES`, and palettes whose entries are rules too. naiad generates these tables from
  upstream's specs (`theme.mjs`) and ports the engine (`theme.ts`, `color.ts`, `dsl.ts`).
- Rules are a small language (`mix`, `lighten`, `darkenHsl`, `contrast`, `adjustHue`, `ifSet`,
  …). Each rule is both computed (the literal value, for numbers and contrast decisions) and
  written as CSS over other aliases (`color-mix(in srgb,var(--_p) 85%,black)`, relative colour
  syntax), so a page that overrides one `--mermaid-*` variable moves the derived ones.
  `contrast(bg, a, b)` becomes a `color(from … srgb-linear …)` expression that picks the ink
  from bg's luminance in the browser. khroma's HSL steps round channels to 10 decimals.
- `themeVariables` values are checked by kind (colour, length, padding, font, filter, weight,
  flag, opacity); a value that fails is dropped with `THEME_VARIABLE_DROPPED`, an unknown name
  is ignored silently. Palettes (`cScale`, `borderColorArray`, …) take an array or a
  comma-separated string (64 entries at most), and `cScale0`–`cScale11`, `cScaleInv<n>`,
  `cScaleLabel<n>` replace one entry. `darkMode: true` switches to the dark rules and the
  theme's dark palettes.
- `theme` must be a string (anything else is ignored, no warning); an unknown name falls back
  to `redux-color` with `THEME_UNAVAILABLE` (`"null"` stands in as `base`). `auto` is the
  default theme plus `dark`: non-colour aliases stay on the root, colours go to a
  `<style>` sheet scoped to `svg[data-p=<id>]`, once plain and once under
  `prefers-color-scheme: dark`.
- The root `fontFamily` also sets `themeVariables.fontFamily` unless that is set
  (`config-snapshot.js`). Text is measured with the theme's font stack, so a classic theme
  (Trebuchet MS) changes the layout.
- `neo` and `neo-dark` set `useGradient`: outlines take `url(#<id>-gradient)`, and the writer
  inserts the `<linearGradient>` as the root's first child when anything refers to it.
- Theme warnings come after the parse warnings: the theme is built at draw time.
- The diagram-scoped `theme` (`flowchart.theme`) beats the root one; naiad applies it from
  the diagram text (below), but render options do not have it (an unknown option).
- `output.cssVariables: false` (an integrator option, `options.cssVariables !== false` in
  `createTheme`): `color`, `font` and `filter` give the value, `length` the number, gradient
  stops the colour; the root declares no aliases and `auto` writes no style sheet (its night
  palette is still resolved, and unused). `number`, `padding`, `value` and palettes are
  unchanged. naiad's `ThemeConfig::no_css_variables`.

## Mermaid 13.0.0-alpha.2

Against alpha.1, only 11 of 796 goldens of the nine diagrams changed (besides
`data-mermaid-version`). What changed, and what naiad does about it:

- **Theme tables.** Each diagram's theme variables moved out of core into its plugin's
  `theme/table.js`: `vars` (the defs, as core's), `rules.light`/`rules.dark`, and `families`
  (`classic`, `redux`, `neo`; each a fallback family, rules, values and tokens, plus a dark
  level). Every spec names its `family`. A variable resolves, highest first: a set
  `themeVariables` value, the family's values (its fallback chain first, the dark level when
  dark), then the family's rules, the spec's rules, the table's dark rules (when dark), its
  light rules and the shared rules. `themeVariables` are checked against core's variables and
  the drawn diagram's table only, so flowchart no longer warns about `pie1`. The DSL gains
  `literal(a)` (a value written as is) and `inline(v[, b])` (the reference's value in place of
  its alias). New shared palettes: `seriesColorArray` (default `BASE_SERIES`),
  `plotColorArray` (`BASE_PLOT`, an empty array counts as unset), `git`, `gitInv`,
  `gitBranchLabel` (8 entries), and `baseScalesFor(darkMode)` fills the scales a spec leaves
  out. The night spec of `auto` resolves its own palettes. Visible: the default theme's `pie3`
  is now `hsl(from var(--_t) h s clamp(0, l - 40, 100) / alpha)`. naiad generates the tables
  (`crates/naiad-core/src/theme/tables.rs`, from `theme.mjs`) and a diagram builds its theme
  with `Theme::with_tables`. Not ported, as no table uses them: nested `section`s and
  `palette`-kind table variables (`theme.mjs` fails if one appears).
- **Config lengths** (`config-length.js` in flowchart, class, state, er): a length is taken
  when it is a number, or a string matching
  `^\s*[+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?\s*$`i, from 0 up to (not including) 10000.
  `null` or unset is the schema default without a warning; anything else (`"80px"`, `-5`,
  `true`) is the schema default (none for class `padding`, which left `configDefaults`, so v12's
  per-shape paddings apply) with one `<SECTION>_CONFIG_IGNORED` warning per key, the first time
  the key is read: `Ignored er.entityPadding: it is not a number from 0 up to 10000; using 15`.
  v12's `parseFloat` reading (`"80px"` as 80) is gone. naiad: `naiad_core::config::ConfigLength`
  and `ConfigLengths`, read in upstream's order.
- **New v13 diagrams**: gantt, gitGraph, info, kanban, cynefin, mindmap, radar, sankey, packet,
  treemap, xychart, wardley and venn have v13 plugins now (rewrites, about 45k lines of JS;
  text output for info, kanban and packet). naiad's v12 ports of them match none of about 540
  v13 renders, so they stay experimental (`in_mermaid_v13: false`) until each is ported from
  v13, one PR each (all thirteen are done, see their sections). The corpus case `detect/info` is now a
  v13 syntax error; a build without the `info` feature fails it with `UnsupportedDiagram`,
  which the harness accepts for a type naiad has not ported or does not build.
- **Core additions** the new diagrams use, ported with them: a tree layout (`layout/tree`, for
  mindmap), user-space gradients and `mix-blend-mode` (venn), a `maxLayoutWork`
  limit (1.5M steps, `LAYOUT_LIMIT`), `keepWords` in label wrapping, `RenderOptions.now` and the
  icon state `'pending'`.

## Mermaid 13.0.0-alpha.3

- **Inline spans** (`text/inline.ts`, D176, D291): without a math or icons extension, every
  `$$…$$` and `fa:fa-…` span is shown as written, and the render warns once per feature:
  `MATH_NOT_RENDERED`, `ICON_NOT_RENDERED`, or `ASCII_DROPPED` (`Text output has no math …`,
  `… no icons …`) in text output. naiad ports this as `naiad_core::text::Inline`, one per render
  on the `Theme` (`Theme::inline`, text output from `ThemeConfig::text_output`); a label laid out
  with `LabelOptions::inline` warns there, and the diagram takes the warnings into its list
  where upstream gives them. Only labels upstream lays out with `ctx.inline` take part (not
  eventmodeling, gitGraph, sankey, treemap, wardley, railroad, info). A diagram's own icon
  warning (architecture, mindmap, usecase, flowchart icon shapes) goes through `Inline::warn`
  and counts as the render's icon warning: whichever comes first is the one given.
- The warnings come in the order upstream gives them, which follows its measuring order:
  quadrant measures the labels above or left of the square and the title first; ishikawa lays
  the diagram out before its text hook; class reads `padding` before its labels and the other
  lengths after; style warnings of a node come after the labels measured before it. Sequence
  also gives its deprecated `SEQUENCE_MATH` once per layout round, after `MATH_NOT_RENDERED`.
- Upstream does not deduplicate warnings: a refused style value used by two style lists warns
  twice (flowchart, agentflow), and every sequence layout round in text output warns again.
- The conformance goldens hold each SVG render's warnings (`<case>.warnings.json`, written when
  there are any); the harness compares codes, messages and order.

Released 2026-11-11. Of the 23 plugins alpha.2 shipped, only core, flowchart and sequence
changed in `dist` (the others got a version bump only), and of 2,346 goldens only two changed
besides `data-mermaid-version`. What changed, and what naiad does about it:

- **Detection.** Every row of the detector table now names its plugin: v13 ships every type
  naiad detects. The `c4` pattern is anchored and ends at a word boundary
  (`/^\s*C4(Context|Container|Component|Dynamic|Deployment)\b/`); before, `C4Container` and
  the others matched anywhere, so `A[C4Container]` in a flowchart was a c4 diagram
  (`detect/c4-pattern-in-*` are flowcharts now). `swimlane-beta` is flowchart's plugin with
  the `swimlane` layout as its default and the config sections `[swimlane, flowchart]`, highest
  first (D534: keys both sections' schemas have are resolved and written into each);
  `flowchart-elk` names the `elk` layout.
- **Flowchart text output** (#603): the plain border cells either side of a group title are
  the ones beside the title's first line, not the whole label block, so a wider second line no
  longer cuts the border (`flowchart/subgraph-title-*`). Ported in `ascii/draw.rs`.
- **Theme.** `actorBkg` and `actorBorder` moved from sequence's table to core's spec (usecase
  reads them too); `softBorder` is core's. The DSL gains `slot(p, n, b)`: palette `p`'s entry
  `n` as a literal colour when the palette is non-empty, else `b` (D474, used by usecase). No
  visible change for the existing diagrams.
- **Config.** New root key `lineHops` (default `false`) and a `swimlane` section
  (`useMaxWidth`, `theme`, `layout: swimlane`, `lineHops: arc`, `ignoreCrossLaneEdges`,
  `optimizeRanksByCrossings`, `automaticLaneOrdering`).
- **Line hops** (`layout/hops`, D537), ported in `naiad_core::svg::hops` and
  `SvgWriter::set_line_hops`: with the root `lineHops` on, the draw step wraps the writer so
  every `outline('edge', 'path')` line is recorded with its coordinate frame (the nearest
  element with a `transform`); at `finish`, straight `L` runs of lines in one frame that cross
  (not at their ends) make one line give way (the horizontal one of a horizontal and a vertical
  run, else the later line) with an arc of radius 6 (`A6,6 0 0,<sweep>`, sweep 1 for runs going
  right or down) or a break (`gap`), shrunk to fit the run (2 px clearance, dropped below 3.6),
  and the new `d` replaces the old one in the markup, searched in drawing order. Curves (`C`),
  corners (`A`, `Q`) and the default `basis` curve never hop. The value is read for its
  JavaScript truthiness: `"gap"` is a break, any other truthy value (`true`, `"arc"`, `1`,
  `"x"`) an arc, and no value is warned about. An engine section's own `lineHops` (`elk`,
  `swimlane`) beats it (see "Swimlane layout" below; naiad has no `elk`). Edges are outlined by flowchart, class,
  state, ER and mindmap.
- **Core layout additions**: `layout/compass` (architecture's grid engine) and
  `layered/sides.js` (`honourSides`, a post-pass that reroutes edge ends to the sides an edge
  asks for; sides are hints, D503) are ported (`naiad_core::layout::compass`, `layout/sides.rs`;
  see "Compass layout" below), and so is `layout/swimlane` (about 3,900 lines; see "Swimlane
  layout" below). A node may
  carry `anchorY`, an edge `sides` and `border`, a graph `align` hints.
- **New plugins** (all `13.0.0-alpha.1`, about 53k lines of JS): agentflow, architecture,
  block, c4, eventmodeling, ishikawa, railroad, requirement, treeView and usecase. All but
  architecture and eventmodeling have text output. naiad's v12 ports of them (and of
  swimlane) matched none of about 690 alpha.3 renders of `conformance/experimental/cases`,
  though every case upstream rejects but five is rejected by naiad too. Each is now ported from
  v13, one PR each, and no experimental crate is left.
- ASCII measurer: a fast path for printable ASCII and box drawing (same result).

## Mermaid 13.0.0

Released 2026-12-16 (`latest`). Every `@mermaid-js` package is now at 13.0.0, so the plugins
finally share core's number; there are no new diagram types. Against beta.6, 908 goldens change
beyond the two lines every SVG gains. The changes, in naiad:

- **SVG root.** The root `<svg>` carries `id` (the render id); `info` prints the new version.
  A diagram with an animated (step) edge writes `data-p` and a `prefers-reduced-motion` rule
  that hides the step dots and highlights (`reducedMotion`); `dur` values are written as
  `toFixed(6)` trimmed.
- **Edge labels (D943).** Graph edge labels sit on the label's anchor, without beta.6's ink
  lift (about 1.27 px lower at 14 px), in flowchart, class, state, er, requirement, c4, block,
  swimlane, agentflow and usecase.
- **Themes.** The redux family's font stack is `"Recursive Variable", Recursive` again before
  the default stack (D929); `default` keeps the Arimo stack. Sequence arrowheads move their tip
  by a pixel; ZenUML reads `--_z*` theme variables.
- **Diagnostics.** Messages no longer name a line ("at line N", "the one at line N"): the range
  says where. A diagnostic at the end of the text is clamped to the text's length (D947).
  Upstream also attaches `related` notes ("The text ends here.", "First declared here."); naiad's
  `Diagnostic` has no such field yet, so they are left out.
- **Headers (D946).** `radar`, `treeView`, `venn`, `wardley`, `cynefin`, `usecase`, `swimlane`
  and the railroad variants are detected without their `-beta` suffix (which still works).
- **Config.** `cdnBase` is gone. Secure keys are stripped before the `look` check, so their
  warnings come first. State, er, kanban, mindmap, requirement and architecture default
  `markdownAlwaysOn` to true at the diagram level when the root option is unset.
- **Preprocess and YAML.** Blank lines before a second closed front-matter block are skipped
  (#8985); the front-matter closer loop follows D940; YAML trims only ASCII blanks.
- **Layout.** Title clearance (`clear_titles`) gains a half-pixel slack and a fallback
  (D917). The swimlane layout gains nested group titles, spike removal and edge-end cropping.
  Labels interleave text runs and inline boxes (#9293).
- **Diagrams.** Flowchart step badges and travelling dots (`stepNumbers`, `stepDuration`); xychart
  clips lines to the plot (D935); pie lays its legend in columns (D616, D942); timeline honours
  author `cScale` overrides (D949); C4 routes elbows around boundary headers; block draws
  rounded diamonds; ZenUML is rewritten around upstream's Core layout (`ZENUML_INCOMPLETE`,
  `ZENUML_INVALID_GROUP_COLOR`); text output warns about dropped inline styles and edge
  animation, and theme warnings come before a diagram's own.
- Not ported (no golden covers them):
  - text output for the diagrams that gained it (mindmap, architecture, class, state, gantt,
    pie, timeline, gitGraph, journey, quadrant, sankey, xychart, eventmodeling, radar, treemap,
    venn, wardley, cynefin, zenuml), and styled text output (`styleCells`, canvas ownership);
  - `related` diagnostic notes;
  - treemap's leaf label fitting with values, `subGraphTitleMargin.top`, label `minWidth` (D930).

## Mermaid 13.0.0-beta.6

Released 2026-12-11 (`v13-beta`). The plugins do not follow core's number: `mermaid` 13.0.0-beta.6
pins, for example, `diagram-c4` at beta.4 and `diagram-gitgraph`, `diagram-kanban` and
`diagram-mindmap` at beta.5, so a plugin's change is read from its own previous version. New
packages: `@mermaid-js/mermaid-base` (the API and registry without bundled diagrams; the
detectors and `config-snapshot.js` moved there) and `@mermaid-js/diagram-zenuml`. About 2,900
goldens changed, most of them through the new default theme. The changes, in naiad:

- **Theme (D909).** `default` is a new theme of a new family, `indigo`, and the default theme;
  an `indigo` table entry states `fallback: 'redux'` and holds only what differs. The old
  `default` is renamed `classic`, with `classic-dark`; `auto` uses `dark` under
  `prefers-color-scheme: dark`. Diagrams tint their nodes and boxes under the indigo family
  (mindmap, timeline, treemap and others) and read new per-slot variables (packet fills and
  strokes, pie strokes, gitGraph inks, kanban column inks, c4 element colours, which moved from
  the c4 config into the theme). Diamonds have rounded corners (`diamondRadius`), as do state
  choices (`stateChoiceRadius`).
- **Font (D895).** The default font stack is `Arimo, Arial, "Liberation Sans", Helvetica,
  sans-serif`, measured with Arimo's widths (Arial's advances); the metrics table now holds
  Arimo and Courier New, and Arial, Liberation Sans and Helvetica map to Arimo. Emoji, flags,
  keycaps and ZWJ sequences measure as one glyph, and a combining mark after a CJK character
  stays with it (D901).
- **Inline links.** Labels read `<a href>` and Markdown `[text](url "title")` links, checked
  with the render's `securityLevel` and `linkSchemes`; the writer draws them as `<a>` around
  their runs and flattens them inside an enclosing node link, with `NESTED_LINK`. Text output
  drops them with `ASCII_DROPPED`. `javascript`, `vbscript`, `data` and `file` links are refused
  even when `linkSchemes` lists them.
- **Warnings.** Every `*_NOT_RENDERED` warning ends with "Use @mermaid-js/mermaid-max or see
  the v13 migration guide." (except an icon one while the icons extension draws). Layout
  `tidy-tree` warns `TIDY_TREE_NOT_INSTALLED`, as ELK does. (`grid` warns `GRID_NOT_INSTALLED`
  too, but naiad always has that layout: see "Grid layout".)
  A directive's unsafe keys are reported only when its JSON reads.
- **Preprocess.** A `---` directly after the front-matter opener closes an empty block only
  when no other fence follows (D894). The YAML reader skips a document-start marker line.
- **Layered engine.** Ends at a node's top or bottom get head room (`headRoom`,
  `markOuterHeads`), and a port under a group's top title is routed below it (`underTopTitle`).
- **Config.** New `groupTitlePosition` (root and per diagram, D899) replaces
  `flowchart.subGraphTitlePosition`; `imageLabels` and `zenuml` are new; `grid` is gone with
  core's grid engine.
- Diagram fixes: gantt resolves forward references in dependency waves and warns
  `GANTT_UNRESOLVED_TASK` (#4424); class's `hideEmptyMembersBox` omits only empty
  compartments; sequence's first-row bump reads only visible participants (#1680);
  architecture reads `architecture` as the header only as the first word (D902); c4 skips
  blank lines before its header (#1697); block places edge labels against exact outlines.
- Not ported (no corpus case uses them, and the defaults draw the same):
  - image labels (`imageLabels`, off by default) and `text/image-label.js`;
  - the title ladder of `groupTitlePosition: auto` (`layout/title-ladder.js`,
    `title-room.js`) and the root `groupTitlePosition`;
  - the embed panel of framed blocks (`svg/framed.js`), since naiad draws no embedded blocks;
  - font tables in format 2 (`fontTables`, not implemented);
  - performance-only rewrites (treemap's fit probes and lean parse, block's spatial index).

## Mermaid 13.0.0-beta.5

Released 2026-12-04 under the new `v13-beta` dist-tag (`v13-alpha` stays at alpha.4); the
packages are at beta.1 to beta.5, `@mermaid-js/shared` at beta.2. Of 6,625 goldens about 1,410
cases changed besides the version text. `mermaid` has no Node entry any more, so it discovers
no plugins there, and `initialize({ discovery: false })` warns `CONFIG_UNKNOWN_KEY`;
`generate.mjs` no longer passes it. The core changes, in naiad's `naiad-core`:

- **Theme.** Colours picked for contrast (`contrast()`) compose: a contrast of contrasts is one
  partition of the background's luminance, written as nested relative colours in linear sRGB
  (`color(from … srgb-linear …)`). `slot()` reads a diagram table's palette variables, opacity
  takes a percentage, and `bandBkg` is gone. `baseScalesFor` moved to `theme/specs/base-scales`.
- **Config.** `markdownAlwaysOn` (a boolean) is an appearance key; `curve` no longer chains
  into the diagram sections; a colour function in a `themeVariables` value from diagram text
  warns `THEME_VARIABLE_DROPPED`. The root `grid` section belongs to the new `grid` engine,
  which naiad does not have yet.
- **Preprocess.** An unclosed directive takes the word after its name (else the rest of the
  text) and warns instead of failing; directives above the front matter apply; front matter may
  follow blank lines, comments and directives; an indented opener whose closer is not indented
  warns `FRONT_MATTER_IGNORED`.
- **Labels.** `labelSource` reads a label once: a written `\n` is a line break outside math, and
  a "`…`" string (or every label, with `markdownAlwaysOn`) is markdown; `MARKDOWN_NOT_READ`
  warns about markdown in a plain label. `layoutLabel` no longer reads `\n`, keeps `<script>`
  and `<style>` as text and no longer warns `HTML_DROPPED`; it draws `sub`, `sup`, `u`/`ins` and
  `s`/`strike`/`del`, and breaks lines after punctuation as UAX #14 allows.
- **securityLevel** has three levels: `strict` (the default), `loose` and `stricter` (relative
  links only). `default`, `antiscript` and `sandbox` warn and act as `strict`.
- **Styles.** Colour functions have their arguments checked, and a style split at commas
  inside a function is joined again.
- **Layered engine.** A node may lean to one side (`bias`), which a self-loop's room now uses:
  a node grows on the side its loop is drawn on. Cycles are broken from the sources first.
  Edges name ports (`LayoutEdge.ports`, D794), each held at a point of a side, beside or behind
  its node, with facing ports laid out again when they land on the wrong side. A group's title
  that a route crosses moves along its band. `layered` no longer draws named sides: the diagram
  passes its model to `honour_sides` (`naiad_core::layout::sides`), which now spreads the ends
  on one side, routes clear of earlier routes and places labels beside them.
- **Compass** moves a node when a later link asks for another side (D720), links the members
  of a group that one outside node reaches through two sides, and moves routes off nodes and
  off edges they run along (D721).
- **Titles** (`placeTitle`, the text output's `finish`) and every diagram's labels go through
  `readLabel`, so a title's tags draw, a written `\n` breaks a text title and markdown outside
  a markdown string warns. Treemap and cynefin labels follow the label rule now; treemap fits a
  label of several lines or styled runs as one block, truncated run by run.
- **Text output** runs the diagram's layout first, so its label warnings come before the text
  hook's own (treeView and block read no layout but still warn in that order).
- Not ported (no corpus case uses them, and the defaults draw the same):
  - the `grid` layout engine (`@mermaid-js/core/layout/grid`) with its `route.curve` and
    `route.radius`, TALA's grown boxes (`grownBox`, D785) and grid pins and placement keys
    (`withConfigPins`, `copyPlacement`, `withPlacementKeys`);
  - `layout: swimlane` prototypes and the swimlane options `fixedRanks`, `swimlaneInLayers` and
    `phase2.fixed`;
  - the `role` option of `layoutLabel` (for extensions that draw whole labels);
  - kanban's `accTitle` and `accDescr` tokens (D742), requirement's `authoredColours` (D815)
    and pie's `hoverClaimed` (D811, set by plugin claims, which naiad has none of).

### JSON diagrams (`@mermaid-js/diagram-json`, new in beta.5)

- One plugin, id `json` with the alias `yaml`, detected last (after usecase) by
  `/^\s*json(?:-beta)?(?![\w-])/` on the body, or on `detectText` (directives cut, `%%`
  comments cut but the last line's) when the body has a `%%`; `/^\s*yaml(?:-beta)?(?![\w-])/`
  right after it detects the same plugin, which parses YAML when the YAML detector matches.
- The source is one strict JSON value (UTF-16 strings, lone surrogates kept) after the header
  and statements; statements (`direction`, `classDef`, `class`, `style`, `accTitle`,
  `accDescr`, and folds written `<path>@{ view: collapsed | expanded }`) may come before or
  after it. The first JSON error stops the parse (`JSON_PARSE`, message `Invalid JSON: …`), so
  no path warnings follow it. A duplicate key warns `JSON_DUPLICATE_KEY` and both rows draw;
  the later value's AST id gets `@n`.
- Every object or array is a box of rows, a row per member; nested ones are summarised
  (`{2 keys}`, `[3 items]`) and linked by a step edge from a port on the row to the child box's
  header, laid out by the graph engine (`layoutKind: 'graph'`, so `layout` applies). `null` is
  measured and drawn in italics through the text element's `font-style`: upstream's runs carry
  the style as a number, which the writer's `spanAttrs` does not read.
- Config: `maxValueWidth` (300) is read as `Number(v ?? 300)`, `collapseDepth` compared with
  `?? Infinity`, `useMaxWidth` true unless it is `false`.
- Text output lays the model out in px (the pipeline's layout) and again in cells, so every
  style warning comes twice in text output.
- YAML: one document (`---`/`...` markers allowed, a second document is an error) read by
  core's `YamlReader` in tree mode (anchors, aliases, duplicate keys kept) through the plugin's
  `yaml-reader` wrapper. naiad ports that tree mode inside `naiad-json` (`yaml_reader.rs`,
  UTF-16 offsets like upstream) rather than in `naiad_core::yaml`, which still reads front
  matter as alpha.2 did: beta.5's other changes to core `yaml.js` (root tab indent, plain
  scalar start order, the end of quoted scalars) are not in core's reader yet. Statements
  (folds too) come before the document; everything after the header's statements is YAML, so a
  fold written after the document is read as a mapping key. Tags and complex (`?`) keys are errors
  (`YAML_SYNTAX`, `Invalid YAML: …`); a duplicate key warns as in JSON.
- An alias (`*name`) draws as a row summarised like its target (`(*name)` marker) with a dashed
  `json-alias` edge (`stroke-dasharray="6 4"`) to the anchored box, or, for a scalar anchor,
  shows the scalar. In px layout the alias edges are graph edges and then rerouted around the
  boxes on a grid (`layout/alias-route.js`); text output leaves them out and warns that it has
  no alias edges. Literal (`|`) block scalars draw one line per line; folded ones keep their
  `\n` in one line. Routing is unbounded upstream (minutes for a few dozen aliases); naiad
  counts its work against `max_layout_work` and fails with `LAYOUT_LIMIT` past it.

## Mermaid 13.0.0-alpha.4

Released 2026-11-26. Every package got a new version (core alpha.4, the diagram plugins
alpha.2 to alpha.4), and of 4,693 goldens 1,215 changed besides `data-mermaid-version`, in every
diagram type. What changed, and where naiad follows it:

- **`@mermaid-js/shared`** is a new package: parser bases, shapes, `svg/document`, `svg/route`,
  the edge-label tag, node paint, config readers and text-output helpers moved there from core
  and the plugins. naiad keeps the same split in `naiad_core::shared` (`graph::edge_label`,
  `document::animate_edge`, `route::{Curve, curve_routing}`, `arrowheads`), and the diagrams that
  used their own copies (agentflow, usecase, ER, architecture, block) now call it.
- **Theme.** New theme variables (`canvasBkg`, `canvasTextColor` and others); secondary and
  tertiary colours are derived with relative `hsl(from …)`. The theme tables come from
  `conformance/tools/theme.mjs` as before.
- **Edges.** Edge labels of ER, usecase and agentflow are bordered, rounded tags; animated
  flowchart, usecase and agentflow edges get an `<animate>` with a fixed dash array; agentflow's
  default curve is `rounded` and an unknown curve warns.
- **Config.** `themeCSS` is removed (noted since 13.0.0): v13 writes no author stylesheet, so
  the CSS never reaches the SVG, and both the source's config and the render options warn
  `CONFIG_REMOVED_KEY` (naiad's options too, where an unknown key would say `OPTION_UNKNOWN`).
  Colours come from `themeVariables` instead. `flowchart.subGraphTitlePosition` is
  new. The key tree comes from `conformance/tools/config.mjs`.
- **Layout.** The layered engine takes grid hooks (`grid: gridHooks(cell)`), which
  `conformance/tools/engine.mjs` follows. Swimlanes break ties by UTF-16 code units instead of the
  locale, take a lane gap (`2 × nodeSpacing` by default), place empty lanes beside their declared
  neighbours, shift paired siblings apart by the arrowhead spacing, keep routes between two nodes
  of one lane inside that lane (#683), and do not shortcut a jog into another edge's end box.
  Most of the rest of the swimlane diff (#843, #726, #687) is a rewrite for speed with the same
  output.
- **C4** draws a new person geometry; mindmap, block, architecture and usecase changed in the
  details the goldens show.
- **New in alpha.4:** the `c4-beta` type (see [C4 diagrams](#c4-diagrams)) and the new wording
  of the parser limits (#721), each ported in its own pull request.

## Integrator limits

`@mermaid-js/core/limits` (R-SEC-5), ported in `naiad_core::limits`:

- `resolveLimits(config, options.limits)`: the defaults (`maxSourceLength` 50,000,
  `maxEdges` 5,000, `maxNodes` 10,000, `maxDepth` 100, `maxOutputLength` 4,000,000,
  `maxLayoutWork` 1,500,000), then the root config's `maxTextSize` and `maxEdges` (v12's
  names), then `limits`. `limits` and `linkSchemes` are integrator *options* (split out of the
  `initialize()` config by `config-snapshot.js`); `maxTextSize`, `maxEdges` and
  `securityLevel` stay config keys. All are `INTEGRATOR_ONLY_KEYS`, which diagram text loses
  with `CONFIG_SECURE_KEY`. A value that is not a non-negative number (`null`, a string,
  `NaN`, `-1`) throws a plain `TypeError` with no error code; unknown names under `limits` are
  ignored silently (naiad warns `OPTION_UNKNOWN`).
- `checkSource` runs in `detect`, before preprocessing, on `text.length` (UTF-16); its message
  always names `maxTextSize`, even when `limits.maxSourceLength` set the limit.
  `checkOutput` runs on the SVG in `drawDiagram` and on the text drawing in `drawText`, with
  the same message for both ("The rendered SVG is …").
- Thrown `LimitError`s carry no diagnostics, so their goldens are `{"code": "LIMIT",
  "diagnostics": []}`; parser limits are diagnostics (`EDGE_LIMIT`, …).
- Plugins hand the limits to their parsers (alpha.4, #721): every diagram type caps its nodes,
  most their edges, and the nested ones their depth. Most use core's `checkLimit` ("The diagram
  has more than N <what>, the limit. …", once, at the first item over the cap: `count > max
  && count - 1 <= max`) and `checkDepth` (the first row deeper than the cap, once the tree is
  built); flowchart, agentflow and swimlane keep their own wording ("Node limit exceeded: …",
  checked before a node is made, `size < max`) and the depth checks of flowchart, agentflow,
  class and sequence are `frames.length === maxDepth + 1`, so a fractional `maxDepth` never
  fires there. What each type counts (the `<what>` of the message) and where it reports is in
  each parser's `check_limits` or `limit_breach` call; a cross-check of 9,895 renders of the
  corpus under small and fractional caps matched upstream's diagnostics exactly (2026-12-01).
  The parsers keep going after a breach (upstream reports every cap it breaks), except that
  naiad stops making class namespaces past the one that broke `maxDepth` and caps both a
  dotted namespace name and brace nesting at `max(maxDepth, 1000)` levels (naiad-only: the
  output grows with the square of the depth, and upstream's `===` check never fires for a
  fractional `maxDepth`). gitGraph's former naiad-only cap of 10,000 commits is now `maxNodes`
  ("commits and branches"). `maxLayoutWork` is read by gantt's schedule (`Steps`,
  a `LIMIT` error) and by C4's SVG router and text router, where it only caps the routing
  budget (`min(budget, maxLayoutWork)`; past it lines go straight). Requirement's style-copy
  cap reports `maxLayoutWork` but is fixed. Core's layout engines count nothing.
  naiad also caps core's text-output route search (`ascii/repair.ts`, a fixed 20M expanded
  cells upstream) at two cells per `maxLayoutWork` step, so a large text diagram stops near
  the same time budget as the rest; with the default limit that is 3M cells, which the
  benchmarks' 2,000-link use case diagram reaches and its 500-link one does not
  (naiad-only; `crates/naiad/tests/text_limits.rs`).
- Agentflow also reads the root `maxTextSize` itself: past it the text is lexed without its
  comments (v12's `cleaned` text), so `{"maxTextSize": 10, "limits": {"maxSourceLength":
  100000}}` changes how a label with a `%%` line reads.
- Count limits compare the number itself, as upstream does, and messages print it as
  JavaScript does (`2.5`); only internal bounds (railroad's recursion guard, sequence's open
  blocks) round it down.

## Compass layout

`@mermaid-js/core/layout/compass` (13.0.0-alpha.3), ported in
`crates/naiad-core/src/layout/compass/`, is architecture's engine (`layoutEngine: compass`). It
is Pele's `placeOnGrid` plus a pixel pass, deterministic, integers on the grid.

- Grid: every node takes a cell; an edge `a:R -- L:b` puts `b` right of `a`, a bend one step
  along the leaving side and one back from the entering side, like sides stack across. `align`
  hints are followed first (as soon as a node is placed), then edges, then like-side edges. Each
  group (innermost first) is laid out alone and placed in its parent as one block; parts that
  are not connected are packed in shelves about `sqrt(2 × area)` wide. A block that lands on a
  taken cell slides past it (facing sides: sideways to the nearer free place, in line with the
  middle of the nodes that reach it the same way).
- An edge without sides takes them from the direction (`LR`: right to left, `TB`: bottom to
  top). Group parents that are missing, the group itself or on a cycle count as none.
- Pixels: empty rows and columns take no room; columns are as wide as their widest box, rows
  split at each node's `anchorY` (default the middle, at most the height). Gaps are 60, widened
  for an edge label (`ceil(width) + 28` across, `ceil(height) + 24` along), groups add their
  padding (the top at least title height + 12) and widen for a title (`width + 20`). Routes are
  orthogonal with 12 px stubs; an end on a group (or with `border`) meets the group's border, in
  line with the other end when the two face each other. Labels sit on the longest flat run if
  it is long enough, else the longest run, moved off nodes (Pele clears the end boxes, v13 also
  the first clear spot along the route). End labels try up to 64 spots beside the end. Group
  titles start 10 in, past edges that come down through them.
- `layered` honours `sides` as hints: ranks and order stay, and an end that a named side moves
  is drawn again at right angles (a stub of `corner` plus marker or head room out of each side,
  through the label, choosing corners by a cost of walls crossed, turns and length). Not on the
  character grid.
- naiad matches upstream on `conformance/engine/compass.json` and `sides.json` (700 random
  graphs with sides, borders, anchors, align hints and nested groups) and on 21,000 more
  generated while porting.

## Config from the diagram text

- `core/config/resolve.ts` merges, lowest first: core defaults, the plugin's section defaults,
  `initialize()`, the front matter's `config`, then each `init` directive in source order. The
  merge is v12's `assignWithDepth`: objects merge, arrays union (new items appended), `null`
  skipped. naiad serializes `Options` (the `initialize()` layer, defaults included), merges the
  text over it with the same rules and reads the result back (`crates/naiad/src/source_config.rs`).
- Diagram text is checked against the schema's key tree (`config.mjs` generates it): unknown
  keys are dropped (`CONFIG_UNKNOWN_KEY`), removed ones too (`CONFIG_REMOVED_KEY`, `htmlLabels`,
  `dompurifyConfig`), `look` anywhere (`LOOK_REMOVED`, once), the integrator's keys
  (`CONFIG_SECURE_KEY`, `securityLevel`, `maxEdges`, …), strings with `<`, `>` or `url(data:`
  (`CONFIG_UNSAFE_VALUE`), theme variables outside `[\d "#%(),.;A-Za-z]` (set to `""`), and
  unbalanced braces in `fontFamily`/`themeCSS` values. The tree is a plain JS object, so
  `Object.prototype` names (`toString`, `valueOf`) count as known keys.
- Directives (`preprocess/directives.ts`): the argument is a bare word or strict JSON in which
  `'` and `"` both quote strings. Bad JSON is an `INVALID_DIRECTIVE` warning, nesting past 64
  `DIRECTIVE_TOO_DEEP`, `__proto__` keys `DIRECTIVE_UNSAFE_KEY`. An `init` object's `config` key
  moves into the diagram's section (v12's `detectInit`); `%%{wrap}%%` is `{wrap: true}`, which
  sequence diagrams read. A truthy front matter `displayMode` becomes `gantt.displayMode`.
- `theme` and `layout` resolve by layer (text, `initialize()`, plugin defaults, core
  defaults), a section's own value beating the root one within a layer
  (`resolveAppearance`). `flowchart-elk` puts `layout: elk` in the plugin layer.
- Graph diagrams (flowchart, class, state, er) warn about a layout naiad does not have:
  `ELK_NOT_INSTALLED` for `elk` and `elk.*`, `LAYOUT_UNKNOWN` for other names but `layered`
  and `dagre`, just before the theme's warnings. All lay out with the layered engine.
- Text config warnings come right after the preprocessor's, before the parse warnings.
- Known difference: an array item dropped as unsafe is `undefined` upstream and `null` in
  naiad, so a journey colour warning names it `"null"` rather than `"undefined"`.
- Known difference: a `null` inside an object inside an array in the render config (`[{"a":
  null}]`) is dropped upstream and kept in naiad, which shows in a warning that prints the
  value (`PACKET_CONFIG_INVALID`).

## Other findings

- `mermaid`'s README says flowchart is the only diagram with a v13 renderer, but pie renders
  in `13.0.0-alpha.1` too.
- Third-party code in core: Pele (layout, labels, escaping, YAML), @braintree/sanitize-url
  (URL sanitising) and mermaid-ascii (the ASCII canvas). All MIT.
- Output numbers are rounded to two decimals (`svg/escape.ts` `num`).
- Render-time warnings (`URL_REFUSED`, `LINK_TARGET_DROPPED` from `svg/url.js`) carry no
  source range: the renderer's `warn` callback gets only a code and a message. naiad keeps
  them rangeless (`Range::default()`) to match.
- Before any type is tried, the registry throws a `SYNTAX` error with no code for a body that
  starts with `---` (after trivia and directives), such as `---{` or `------`, which are not
  front matter. naiad returns `Error::Parse` with one `SYNTAX` error diagnostic carrying
  upstream's message, for every diagram type.
- Every diagram plugin writes the same root `<svg>` (xmlns, class, viewBox, width/height or
  `max-width`, role, aria attributes, `data-mermaid-version`, style, fonts, then `<title>` and
  `<desc>`); naiad shares it as `naiad_core::svg::open_root`.

## Sequence diagrams

- The parser keeps v12's grammar (`sequenceDiagram.jison`) as a hand-written lexer with the
  same start conditions and a recursive-descent parser. Participant types other than `actor`
  are written as data (`participant Q@{ "type": "queue" }`); `queue Q` is a parse error.
- The layout has two profiles, px for SVG and cells for ASCII; naiad ports px only so far. Rows are
  laid out top to bottom with a bounds stack per open frame (loops, alt, rect, boxes).
- The default theme carries `actorGlyphBand` and a 12-colour `borderColorArray`, so every
  participant gets a tint (`data-color-id="color-N"`) and actors use the "neo" band layout.
- The render step reads the fonts and metrics from the config again rather than from the
  layout, and re-checks custom font families; naiad does the same.

## Class diagrams

- The lexer keeps v12's grammar (`classDiagram.jison`) as a hand-written lexer with the same
  start conditions; the parser is recursive descent over its tokens, and `ClassDB`'s
  behaviour (member parsing, generics with `~`, `cssClass`, namespaces) is reproduced in the
  model builder. Member lines are split as v12's backtracking regex split them, with a linear
  scan.
- Layout is core's layered engine. Class boxes are measured as v12's `classBox`: a header
  (annotation and name), then attribute and method compartments with fixed paddings. The
  `padding` key is left out of the config defaults on purpose: unset, class boxes pad 12,
  notes 6 and namespaces 16, as in v12; set, it pads all three.
- Edges are drawn with `flowchart.curve` (default `rounded`), as v12 drew them, so the facade
  copies the flowchart section's curve into the class config. The route code is the
  flowchart's.
- Multiplicities are end labels placed by the engine; markers reserve a fixed room per type
  (`MARKER_ROOM`) so theme marker variables never move the layout.
- `click … call` and `callback` are parsed and reported as `CALLBACK_IGNORED` warnings, since
  callbacks need the interactions plugin.

## State diagrams

- The lexer keeps v12's grammar (`stateDiagram.jison`) as a hand-written lexer that steps
  through the same start conditions. Several rules look ahead with regexes (the end of the
  line, a `{`, a `<<marker>>`, a closing quote, `end note`); naiad memoises each look-ahead
  as upstream does, and evaluates them in upstream's short-circuit order, since a memo filled
  early changes later matches. The parser hands out AST ids (`n:name`, `n:name@2`, edge and
  statement ids) in upstream's order, so diagnostics and SVG ids match.
- The builder ports v12's `StateDB` (`extract`, `describe`, regions split at `--`). A
  composite takes one description line: a second one (`C : one` and `C : two` for a
  composite `C`) is a `COMPOSITE_DESCRIPTION` error.
- Layout is core's layered engine with curved routes. Start, end, choice, fork and join take
  no rank span; a composite whose regions have no other children gets no side padding, and
  the regions are stretched to the composite's width to draw the dividers.
- A scope's direction is its own `direction` unless a transition or note crosses it, then
  its parent's. Upstream looks this up recursively, so a composite nested in one of the same
  name (a parent cycle) that an edge crosses overflows the stack. Core reports that as a
  `LIMIT` error ("The diagram is nested too deeply to draw."); naiad reports `DEPTH_LIMIT`.
- Transition labels are drawn on a rect in the edge label colour; notes are nodes joined to
  their state by a dashed edge.

## ER diagrams

- The lexer keeps v12's grammar (`erDiagram.jison`): its start conditions (block,
  backquoted type, accessible title and description, style) and its rule order, word
  cardinalities (`one or more`, `only one`, `0+`) and lines (`to`, `optionally to`)
  included. Entities (`#quot;`, `#35;`) are replaced in the lexer's view of the source, as
  upstream does, and decoded in the text they end up in.
- The builder ports v12's `ErDB`: entities in first-mention order, an alias from the first
  `A[Alias]` that sets one, attributes keyed `a:Entity.name` (a repeated name gets `#2`),
  relationships keyed `e:A>B`, and subgraphs in close order. A reopened subgraph id names
  every subgraph with it; a relationship to a subgraph name ends on the last one.
- Tables are v12's `erBox`: four columns (type, name, keys, comment), each as wide as its
  widest cell plus `entityPadding`; the keys and comment columns are left out when empty. A
  name wider than the columns spreads the difference evenly. `~T~` in a type reads as `<T>`.
- Layout is core's layered engine with stepped routes; corners are rounded by up to 5px.
  Self-loops and the port pitch are widened so that the cardinality marks fit, and ends that
  leave one side of a box closer than a mark's span are drawn narrower.
- Each entity takes a palette slot (`borderColorArray`, `bkgColorArray`) by declaration
  order; an author's `style` or `classDef` wins over it. `mdParent` (`u`) draws no mark.
- The `\n` v12 appends to the text starts at the source's end and ends after the last
  character the lexer saw, so an error on it after a trailing comment (`%%s`) has a range
  that ends before it starts (`3..0`). naiad reports the same range (found by fuzzing).

## User journeys

- The lexer keeps v12's grammar (`journey.jison`): `title`, `section`, tasks (`name: score:
  actors`), accessible title and description, and `%%` comments only on a line of their own.
  `#` and `;` end text, so `&amp;` does not parse, but `#name;` entities (`#35;`, `#quot;`)
  are swapped for placeholders first, as in v12, and decoded in the text. Scores are read with
  JavaScript's `Number`, so `0x4` is 4, `' 3 '` is 3 and a word is `NaN`.
- Actors are the union of every task's people, sorted by UTF-16 code unit (v12 sorts a `Set`);
  `''` takes no colour slot and no legend row. The legend is v12's `drawActorLegend`; when it
  is wider than `leftMargin`, the tasks start right of it instead.
- Tasks are laid out left to right. A band covers each run of tasks under one section name, so
  a repeated section name next to its run folds into it; sections that open no band get an
  empty `g.journey-section.empty` so every line keeps its `data-ast`. Bands take
  `fillType0`…`fillType7` in turn.
- A face is drawn at its score clamped to 0–5, `NaN` at 3, and its mouth follows the score as
  written (`NaN` is flat). Scores outside 0–5 or not numbers give one `JOURNEY_SCORE` warning.
- Dots use the theme's `actor0`…`actor5` when a theme sets one, else `actorColours`, else v12's
  six colours. Colour keys are checked with core's `checkColor`; a refused one warns
  (`STYLE_VALUE_DROPPED`). Config lengths outside 0–10000 or not numbers warn
  (`JOURNEY_CONFIG`) and use the default. v12's other keys (`boxMargin`, `sectionFills`, …)
  are in upstream's defaults but read by nothing.
- There are no node or depth limits; layout is linear in the number of tasks and actors.

## Timelines

- The lexer keeps v12's grammar (`timeline.jison`): `timeline`, `timeline LR` or `timeline TD`
  (a bare one is LR), `title` and `section` taking the rest of the line (a bare keyword takes
  the next line), periods (`[^#:\n]+`) and events (`:`, one blank, then text up to a `:` that
  a blank follows). `#` starts a comment anywhere in INITIAL; `#name;` entities are swapped for
  placeholders first. An event before any period is an error (v12's DB threw).
- The last in-text `title` wins when it is not blank; else the front-matter title.
- LR: periods are columns 200 px apart, grouped under their section (a section box spans its
  columns, an empty one takes one). Box heights are the label plus `fontSize × 0.55` plus the
  padding, where `fontSize` is the root config key (default 16; `Options.fontSize` in naiad).
  It is the only diagram that reads the root key: a value that is not a number of at least 0
  (a string too) warns `TIMELINE_CONFIG_IGNORED` and uses 16. Every connector is as long as the tallest event stack.
- TD: periods left of a vertical axis, events right of it, each with its own connector.
- Colours: the redux theme fills each box with its `borderColorArray` slot (sections by
  ordinal, periods by section, or by their own index without sections unless
  `disableMulticolor`); events are those colours at 120% brightness, computed into hex.
- `timeline.leftMargin` and `timeline.padding` are any number of at least 0; others warn
  (`TIMELINE_CONFIG_IGNORED`). There are no node or depth limits; layout is linear.

## Quadrant charts

`@mermaid-js/diagram-quadrant` (plugin id `quadrantChart`, ported as `crates/naiad-quadrant`).

- The detector is v12's `/^\s*quadrantChart/`, which is case-sensitive, but the lexer is
  case-insensitive (ASCII letters only), so `X-AXIS` and `QUADRANT-1` work after the header.
- The lexer runs v12's `quadrant.jison` rules on v12's own text: comments and directives cut,
  CR read as LF, leading blanks trimmed, `#name;` and `#123;` turned into v12's entity
  placeholders (the first placeholder character takes the source range, the rest are
  zero-width), and a `\n` appended. Per start condition the first matching rule wins.
- A coordinate is lexed as `1` or `0` followed by any non-line-break character and digits, so
  `0x1`, `0e5`, `0b1` and `0o1` lex. The layout reads the coordinate with JavaScript
  `Number()` and drops a point outside [0, 1] with a `QUADRANT_POINT_INVALID` warning. Such a
  point still counts as "has points", so the x axis moves to the bottom and the quadrant labels
  to the top. `1.5` does not lex: the `.5` is an `UNEXPECTED_CHARACTER` error.
- Labels outside quotes cannot hold `<`, `>`, `(`, `)`, `[`, `]`, `{`, `}`, `@`, `^`, `~` or
  `|` (`UNEXPECTED_CHARACTER` with a hint to quote them), so `<br>` and HTML need a quoted
  label. A title takes the rest of its line and needs no quotes.
- Styles are checked as v12's `parseStyles`: `radius: <digits>`, `color` and `stroke-color`
  as 3- or 6-digit hex with an optional `#` (the renderer adds it), and `stroke-width: <n>px`.
  A point's own styles override its `:::class`. An unset stroke draws no stroke, and a stroke
  counts towards the bounds only when it is drawn.
- `quadrantChart` config: the lengths take a finite number of 0 or more, or a string that reads
  as one; anything else falls back to the default with a `QUADRANT_CONFIG_INVALID` warning.
  `null` counts as unset, with no warning. The square is clamped at size 0 for a tiny chart.
- Labels are laid out with core's label layout and no wrap width. A single plain run is v12's
  one `<text>` with `dominant-baseline` and `text-anchor`. Labels above or left of the square
  grow away from it by their extra lines, and the title also moves up by a top x axis's extra
  lines. The `viewBox` starts at `0 0 chartWidth chartHeight` and grows over labels and points
  drawn past it (it can start at negative coordinates).

## Gantt charts

`@mermaid-js/diagram-gantt` is a rewrite of v12's gantt chart that keeps v12's schedule and
geometry: its lexer and parser replace the jison grammar, `schedule/` is `ganttDb.js`'s
`getTasks()`, `layout/` places what `ganttRenderer.js` drew, and `dates/` is Pele's port of
the dayjs and d3-time code v12 called. `crates/naiad-gantt` ports it file by file.

- The chart is scheduled at the render's `now` (`RenderOptions.now`, else `Date.now()`) in the
  process's local time zone. naiad fixes both: `REFERENCE_NOW` (2000-01-01T00:00:00Z) and UTC,
  and `conformance/tools/generate.mjs` renders with `now` and `TZ=UTC` to match. The today line
  is drawn when `now` falls in the chart (unless `todayMarker off`); its style is
  `todayMarker` split at `,`, checked like any style (`STYLE_*` warnings).
- Start dates that are not in `dateFormat` fall back to `new Date(string)`, V8's parser: the
  ECMAScript date time string format, then V8's legacy reading (`Jan 5 2024`, `2024/01/05`;
  `Jan 5` and `5/6` take the year 2001, V8's default); `crates/naiad-gantt/src/v8date.rs`
  ports it.
- Schedule errors are `SEMANTIC` with a diagnostic at the task's data (`GANTT_INVALID_DATE`,
  `GANTT_NO_START`, `GANTT_TOO_MANY_FIELDS`, `GANTT_EXCLUDED_ALL` after 10,000 pushed days),
  naiad's `Error::Parse`. Walking days against `excludes` counts against
  `limits.maxLayoutWork` (1,500,000 steps by default, one counter for the schedule and the
  drawn excluded ranges): upstream's `LIMIT`, naiad's `LAYOUT_LIMIT`.
- Warnings, in this order: the config values the layout cannot use (`GANTT_CONFIG_IGNORED`:
  a length that is not a number of at least 0, `numberSectionStyles` below 1, a font size that
  is neither a number nor a CSS size), unknown ids (`GANTT_UNKNOWN_TASK`, one warning listing
  `after`, `until` and click ids), ends that are neither a date nor a duration
  (`GANTT_BAD_DURATION`), excluded days not drawn over more than 72 months
  (`GANTT_EXCLUDES_NOT_DRAWN`), an unusable `tickInterval` (`GANTT_TICK_INTERVAL_IGNORED`),
  then the render's (`URL_REFUSED`, style warnings). `click … call` warns `CALLBACK_IGNORED`
  at the first such click, at parse time.
- `byStart` sorts with a comparator that treats unresolved tasks as equal to everything, which
  is not consistent, so the order is whatever V8's `Array.prototype.sort` (TimSort: binary
  insertion below 32 elements, runs and merges above) makes of it; naiad ports that.
- The `gantt` section's `theme`, when a string, beats the root `theme` (core's
  `resolveAppearance`, as for venn).
- Colours come from the plugin's theme table (v12 theme-base's derivations, the same in every
  theme; dark themes fill done tasks with `lightenHsl(mainBkg, 16%)`). Slots at or past 4
  (`numberSectionStyles` above 4) get no state colours (`textColor`); a clickable label is
  `#003163` in every theme. A linked task's bar and label go into one `<a href>` (no `target`)
  after all the others; an unsafe URL draws it unlinked.
- A label is one `<text>` with v12's anchor when it is one plain run, else the core label
  writer; section titles break at v12's `<br>` forms only, other markup is shown as written.
  A section statement with no title of its own (a repeated name, no rows) is an empty
  `<g class="sectionTitle">` with its `data-ast`.

## Text output

- `renderAscii` (core `ascii/`, plus `ascii.js` in the flowchart, sequence and ER plugins)
  draws in character cells. Other v13 types fail with `UNSUPPORTED_FORMAT`; types v13 does
  not have fail with `UNSUPPORTED_DIAGRAM`, as for SVG.
- Flowcharts lay out with the same layered engine on the cell profile (grid 1, stepped
  routes), boxes sized in cells (label width + 2·(padding + 1)). Routes are snapped to cells,
  then `repairRoutes` re-routes colliding edges with an A* search in growing windows (4, 16,
  64 cells, turn penalty 3, 400,000 steps at most); an edge it cannot place warns
  `ASCII_ROUTE`. Upstream has no limit on the steps of a whole drawing; naiad stops repairing
  after 20 million (a 300-node, 600-edge flowchart takes about 7 million) and keeps the
  snapped routes left, so a hostile input cannot search for long.
- `ascii.maxWidth` becomes the layout's available width (it tightens spacing and may switch
  LR to TB); the drawing is never cropped. `mermaid`'s `api.js` (not the plugins) adds
  `ASCII_TOO_WIDE` after the other warnings when it still does not fit; naiad's facade does
  the same.
- Text output always uses the built-in layout: any other `layout` (including
  `flowchart-elk`) warns `ASCII_DROPPED`, without the SVG path's `ELK_NOT_INSTALLED`.
- Cell widths: a grapheme cluster is 0 cells if every code point is a mark, control or format
  character, 2 if any is emoji presentation, a regional indicator or U+FE0F, or East Asian
  wide/fullwidth, else 1. The Unicode property tables come from Node's regular expressions
  (`ascii.mjs`).
- Sequence diagrams lay out with the px layout's code on a cell table (`layout/metrics.js`
  `CELL`): no glyph bands for actor or database symbols, boxes as wide as their label (at
  least 19 cells for wrapping), halves rounded down, and the sequence number written in
  front of the message text (`1. text`). Upstream then runs extra rounds: labels that would
  touch a box border or a lifeline get more room (at most two rounds), and boxes grow for
  self messages and notes that overran them. Fragment titles and note text are moved clear
  of box borders. Participant kinds other than participant, actor and database are drawn as
  plain boxes and warn `ASCII_SHAPE`; plain ASCII has no half arrowheads (`-|\`), so they
  are drawn as full heads and listed there as `half-arrowhead`.
  Upstream has no size limit; naiad refuses a sequence drawing of more than 16 million cells
  (`MAX_CELLS`, as for flowchart routing) with an internal error, and finds the clear place
  for a label by jumping past blocking columns rather than one cell at a time (same result).
- Sequence `ASCII_DROPPED` warnings: box colours or `rect`, bold or italic text (markdown or
  a bold `*FontWeight`), actor menus (`links`, `properties`), and accessibility. The last
  one fires for any `accTitle`/`accDescr` statement, even an empty one; flowcharts only
  warn when the text is non-empty.
- ER diagrams lay out with the same code on the cell profile (`layout/prepare.js`): rules take
  a cell, column widths share the spare room in whole cells (the rest to the last column), the
  rank gap is at least 6 cells (two ends of 2 cells each and a line cell between), and only
  `er.*` sizes the author set apart from the default convert; `er.entityPadding` and
  `er.diagramPadding` do not apply. `mermaid`'s `api.js` gives every graph a text render lays
  out `ascii.maxWidth` as the engine's available width, so ER text tightens like flowcharts.
  Any `style`, `classDef` or `class` statement warns `ASCII_DROPPED`, as does any
  `accTitle`/`accDescr` statement, even an empty one.

## XY charts

`crates/naiad-xychart` ports `@mermaid-js/diagram-xychart` 13.0.0-alpha.2: v12's jison
grammar and DB as a hand-written lexer and recursive-descent parser, and v12's chart builder
as a custom layout (`layoutKind: 'custom'`), drawn in v13's style. SVG only. The config
section is `xyChart`; the plugin id is `xychart`.

- The lexer reproduces v12's jison lexer, rule for rule and in its start conditions, on the
  text v12 saw: front matter located first, directives cut out as v12's regex finds them
  (`v12-text`), entities decoded. All rules are case-insensitive; `vertical` and
  `horizontal` need no boundary (`verticalx` is two tokens); v12's broken `md_string` rules
  (a literal that never matches by accident) are kept as dead tokens. Numbers have no
  exponent. Unquoted text joins its tokens without the spaces between them.
- Parse errors are `UNEXPECTED` (with hints), `UNEXPECTED_CHARACTER` and `UNCLOSED_STRING`;
  the parser recovers at the next statement. `XYCHART_NO_PLOT` (an error) is a chart without
  a `bar` or `line` (v12 threw while drawing it). Warnings: `XYCHART_UNCLOSED_DESCRIPTION`
  (an `accDescr {` without `}`: no description) and `XYCHART_PLOT_BEFORE_AXIS` (plots before
  an `x-axis` keep the x values they had, with each such plot as a related range).
  Diagnostics are sorted by start. A `xychart` header with another letter case is not
  detected (`UNSUPPORTED_DIAGRAM`).
- The model is v12's DB after the same statements: an x axis without data spreads plots over
  `1..n`, the y range comes from the plots read before a `y-axis` gives one, a band axis cuts
  a plot to its category count and leaves a missing value without `y`.
- Config: every number may also be a numeric string; a value of the wrong type (or a number
  that is not finite) keeps the default with an `XYCHART_CONFIG_INVALID` warning, worded
  `xyChart.width is "wide", not a number; using the default 700`. Negative and zero lengths
  are taken. `chartOrientation` other than `vertical` or `horizontal` warns and is vertical;
  the chart's own header wins over it. `labelRotation` outside ±90 is 0. Upstream warns in
  key order: the top-level keys, the orientation, then the x and y axes.
- Layout is v12's builder: the plot reserves its share, then the title, the axes and the
  legend (only when it fits) take what they need and the plot grows into the rest. Values are
  held to ±1e300; an axis range of min = max draws at the middle (`XYCHART_EMPTY_RANGE`), a
  plot with fewer values than categories leaves those points out (`XYCHART_MISSING_VALUE`).
  The `viewBox` grows to cover everything drawn. Data labels each use their own plot's values
  (v12 used the first plot's); the font size steps down from a start until every label fits
  (`XYCHART_LABEL_TOO_SMALL` when none does). On an infinite start upstream loops for ever;
  naiad gives up (no labels). A non-finite length throws (`INTERNAL`), as `width: 1e308`
  does.
- Text is core's label layout (`<br>`, `<b>`, …) and core's measurer; a label that is one
  plain run is written as v12's single `<text>` with `dominant-baseline` and
  `translate(x,y) rotate(r)`, otherwise through core's label writer in the same frame.
- Paint: the plugin's theme table (12 colours and the palette `xyChartPlotColorPalette`,
  from `plotColorArray`, nested under `themeVariables.xyChart`). Plot `i` takes palette slot
  `i mod length`. Each colour is read only when something drawn uses it, so only those
  aliases are declared. Theme tables can hold palettes now (`Kind::Palette` in core).

## Venn diagrams

`crates/naiad-venn` ports `@mermaid-js/diagram-venn` 13.0.0-alpha.2: v12's jison grammar and
DB as a hand-written lexer and recursive-descent parser, and a custom layout
(`layoutKind: 'custom'`) built on the plugin's own port of @upsetjs/venn.js and fmin, drawn
in v13's style. SVG only. The plugin id and config section are `venn`; the header is
`venn-beta` (case-sensitive).

- The lexer is v12's on the text v12 saw (`v12-text`: CR to LF, entities masked, directives
  cut out), with v12's indent mode: a line indented under a `set` or `union` is a text node
  of that area. Keywords are case-insensitive. Statements need no separator.
- Parse errors are `UNEXPECTED` (with hints), `UNEXPECTED_CHARACTER`, `UNCLOSED_LABEL` and
  `UNCLOSED_STRING`; the parser recovers at the next statement. v12's two DB errors are
  error diagnostics too (`VENN_UNION_ONE_SET`, `VENN_UNKNOWN_SET`), as is a diagram without
  sets (`VENN_EMPTY`). Warnings: `VENN_DUPLICATE` (each copy is drawn, the last size counts),
  `VENN_INVALID_SIZE` (below 0, laid out as 0), `VENN_UNKNOWN_TARGET` (a `style` naming no
  area) and, from the layout, `VENN_ZERO_SET` (a set of size 0 is not drawn, nor any overlap
  with it). Each warning lists every place in one message. Diagnostics are sorted by start.
- The model keeps every declaration in order; ids sort in UTF-16 order (`union B,A` is
  `A+B`). The default size is 10 for a set and 10 / n² for an overlap of n sets.
- Config (`width` 800, `height` 450, `padding` 15, `useDebugLayout`, `useMaxWidth`) is read
  without warnings: a length is a number or a numeric string at least its minimum (1, 1, 0),
  else its default. A string `venn.theme` (v12's per-diagram theme) beats the root `theme`,
  as core's `resolveAppearance` does for any section's `theme`; naiad's facade does that for
  options too, not only for config in the text.
- Layout: the missing pairwise overlaps are added, the circles solved once (greedy start,
  and from 8 areas on a constrained MDS start: conjugate gradient
  from points drawn by mulberry32 with seed `0x2f6b5a1d`; then Nelder-Mead on the loss), turned to π/2, packed and scaled into the box. Lengths
  are v12's at a 1600 px reference, scaled by `width / 1600`. Labels keep at most three lines
  (lines past the second join the third), wrap at the narrowest width that keeps them to
  three (found by halving), and move down off the labels before them. Text nodes sit in a grid inside the circle venn.js finds for their area.
  Positions are rounded as upstream writes them (`Math.floor` for labels), so naiad uses
  `naiad_core::jsmath` (V8's `atan2`, `acos`, `hypot`).
- naiad's own: a work budget for the solver (`LAYOUT_LIMIT`, an error); a layout that would
  draw a non-finite number fails with `INTERNAL`, as upstream throws.
- Paint: the plugin's theme table. Set `i` takes slot `i mod n` of the slots `venn1`-`venn8`
  that have a value (an author's `venn<k>`, else the palette `borderColorArray`'s entry, else
  the theme's; `currentColor` slots are skipped), else `primaryColor`. Set labels are the
  set's colour lightened (dark background) or darkened by 30 HSL points. `style` properties
  merge per area in order; `fill`, `stroke`, `color` and the font keys are checked with
  core's `checkColor` / `checkStyle` once per target.

## Packet diagrams

`@mermaid-js/diagram-packet` (ported in `crates/naiad-packet`; `mermaid@13.0.0-alpha.2` ships
it as 13.0.0-alpha.1) rewrites v12's packet diagram with v12's grammar and row splitting.

- Detection is v12's `/^\s*packet(-beta)?/`, so `packetx` is detected and then fails. The
  lexer has v12's Chevrotain rules in order: `packet-beta` (no boundary after it, so
  `packet-beta0` is the keyword and `0`), `packet` (followed by `%%`, a blank or the end), `-`
  (unless YAML matches, its longer alternative), `+`, `:`, the accessibility statements and
  title, `INT` (`0|[1-9][0-9]*(?!\.)`: `01` is `0` then `1`, and `10.` backtracks to `1`,
  `0`, then an error), strings in `"` or `'` with `\` escaping anything but a line end (the
  value converter maps `\n`, `\t`, … and drops the backslash otherwise), line breaks, blanks,
  YAML, directives and comments.
- The grammar is v12's, but errors are reported per line and the parse goes on. v12's
  `populate` checks are error diagnostics with v12's messages: `PACKET_END_BEFORE_START`,
  `PACKET_NOT_CONTIGUOUS` and `PACKET_ZERO_BITS`. After a field whose bits could not be read,
  counting restarts at the next field's start, so one broken field gives one error. Fields are
  split at row ends up to v12's 10,000 rows; the first field the cap cuts warns
  `PACKET_TRUNCATED`. The model's fields carry their AST ids (`field:0-15`, `field:0-15@2`),
  which the SVG writes as `data-ast` on a field's first block.
- Config (`packetConfig`): lengths may be numbers or non-blank numeric strings (JavaScript's
  `Number`); one that is not finite and at least its minimum (1 for `rowHeight`, `bitWidth`
  and `bitsPerRow`, which must also be whole; 0 for the paddings) is the default with a
  `PACKET_CONFIG_INVALID` warning at the body's start. `showBits` is JavaScript truthiness,
  `bitOrder` is descending only for `"descending"`, and only `useMaxWidth: false` turns
  max-width off. A `null` from the render config is the default (core drops it).
- Layout: v12's canvas (`bitWidth * bitsPerRow + 2` wide, one row pitch more than the rows
  when there is a title). A label wider than its block shrinks, scaled by the overflow, at most
  four times, down to the bit-number size. The title's first line is centred where v12 put it;
  a taller title moves down onto the last row. The viewBox is the union of everything drawn
  (blocks with their stroke, labels, bit numbers, title), width and height rounded up and at
  least 1.
- Theme: the plugin's table (`packetBlockFillColor`, …, font sizes 10, 12 and 14, stroke 1)
  with v12's dark colours in each family's dark themes. Its variables can also be set nested,
  as `themeVariables.packet.labelColor`; a flat name the author set wins (core's `flatten`,
  ported in `naiad_core::theme`). The root carries the inherited label `fill`, the bit-number
  `font-size` and `stroke-width`.
- Text output: two columns a bit, rows apart with a line of bit numbers above each (a number
  that would touch the one before it is left out) or one table without `showBits`, labels cut
  with `…` (`~` in the `ascii` charset), the title centred below and wrapped to `maxWidth`.
  It warns `ASCII_DROPPED` for bold or italic labels and for `accTitle`/`accDescr`.
- naiad's own limits (upstream has none): a render that would draw more than 4,000,000 bytes
  of labels (a long field repeats its label on every row) fails with `NODE_LIMIT`, and text
  output refuses a drawing of more than 16 million cells.

## Sankey diagrams

`@mermaid-js/diagram-sankey` (ported in `crates/naiad-sankey`; `mermaid@13.0.0-alpha.2` ships
it as 13.0.0-alpha.1) rewrites v12's sankey with a hand-written lexer and parser, its own
copy of d3-sankey and v12's look. It has no theme table and no text form.

- Detection is v12's `/^\s*sankey(-beta)?/` with no word boundary, so `sankeyx` is detected
  and then fails to parse. The lexer reproduces v12's text rewrites before lexing: line ends
  become `\n`, quotes in tags become `'`, entities `#\w+;` become a stall character (a run of
  them is one error token), and the whole text is trimmed with runs of line breaks collapsed
  (so blank lines are fine and indentation belongs to the first field). States are v12's
  (CSV, quoted text); comments, directives and a dropped `;` are trivia.
- Rows are RFC 4180 CSV with three fields; errors are reported per row with v12's messages
  and hints, and the parse goes on at the next line. Values are `parseFloat` of the trimmed
  third field: text after the number warns `SANKEY_VALUE_TRAILING_TEXT`, and values that are
  `NaN`, negative or infinite warn once (`SANKEY_INVALID_VALUE`) and count as a flow of 0. A
  cycle is an error, `SANKEY_CYCLE`, one per strongly connected component (Tarjan's
  algorithm). Diagnostics are sorted by their start. The integrator's limits (`maxNodes`
  10,000, `maxEdges` 5,000) fire once each, at the first node or link past them; a raw parse
  has none.
- Config: one `SANKEY_CONFIG_INVALID` warning per bad key, in upstream's reader order, with
  the message `sankey.K is V, not W; using the default D` (V as `JSON.stringify` writes it,
  `naiad_core::jsnum::json_stringify`). Lengths are numbers or numeric strings. Colours
  `nodeColors` drops (not strings, or too long) are listed in one `SANKEY_COLOR_INVALID`
  warning. Object entries are read in JavaScript's order (integer keys first).
- Layout: upstream's d3-sankey scales the flows by a power of two that brings the largest
  into [1, 2), finds the longest paths in one pass in topological order, and sorts stably
  (`sort_links` is an insertion sort with a move budget, then a merge sort). Six iterations,
  decay 0.99. Labels are `id prefix round(value*100)/100 suffix` at 14 px, 6 px from the node;
  `nodePadding` gains 15 with values shown. Nodes take Tableau10 colours in order, skipping
  the ones `nodeColors` names. The viewBox is the union of everything drawn. A length that
  overflows to infinity inside the drawing fails with `INTERNAL` (`Cannot write the number
  Infinity into SVG`), but one that only reaches the root's size is written there
  (`viewBox="0 0 Infinity 400"`); naiad's image output refuses such an SVG.
- Render: `g.nodes` (one `g.node` with its rect each), then `g.node-labels` (with
  `labelStyle: outlined`, every halo label, then every label), then `g.links`, each link in
  a `g.link` blended with `mix-blend-mode:multiply`. Gradient links use user-space
  `linearGradient`s in the root's `<defs>`, after the theme's gradient, named
  `${scope}-g-${hash36(key)}` and shared by links with the same ends and colours
  (`SvgWriter::linear_gradient` in naiad-core). The front matter's title is the root's
  `<title>`; there is no `accTitle` syntax.

## Cynefin diagrams

`@mermaid-js/diagram-cynefin` 13.0.0-alpha.2 (ported in `crates/naiad-cynefin`) rewrites v12's
Langium-parsed Cynefin diagram with a hand-written lexer and parser and v12's fixed canvas. It
has a theme table and no text form.

- Detection is v12's `/^\s*cynefin-beta(?:[\s:]|$)/` on the text after the front matter, with
  directives cut out of the header (`cynefin-%%{init: {}}%%beta` is detected) and
  `cynefin-beta%% c` detected when a line break follows, as v12 removed comments.
- The lexer has v12's Chevrotain token order (the header, `-->`, `:`, the five domain names as
  prefixes, so `complexity` lexes `complex` then fails at `i`, accessibility statements and
  the title, strings in `"` or `'` with `\` escapes, line breaks, blanks, YAML, directives and
  comments). Errors are per line and the parse goes on (`UNEXPECTED`, `UNCLOSED_STRING`,
  `UNCLOSED_ACC_DESCR`, `UNEXPECTED_CHARACTER` with v12's character explanations); the
  diagnostics are sorted by start.
- A domain written again replaces its items and keeps its first block's place, with a
  `CYNEFIN_DUPLICATE_DOMAIN` warning; a transition from a domain to itself is dropped with
  `CYNEFIN_SELF_LOOP`; an empty label is no label. AST ids: `d:<domain>`, `i:<domain>/<label>`
  and `t:<from>><to>`, with `@n` (domains, items) or `#n` (transitions) for repeats, and the
  label percent-encoded where it would break the id. The SVG writes them as `data-ast`.
- Config (`cynefinOptions`): `width` and `height` must be numbers of 1 or more, `padding` of 0
  or more, and each must keep the canvas finite times the layout's headroom (16), else the
  default with a `CYNEFIN_CONFIG_INVALID` warning (`cynefin.width is "x", not a number of 1 or
  more; using the default 800`). Strings are not numbers here. `boundaryAmplitude` is clamped
  to [0, 50] (with a warning), `seed` must be finite, `showDomainDescriptions` is read for
  truth, and only `useMaxWidth: false` turns max-width off. The warnings come after the theme's,
  at layout. A size that passes the check can still overflow when written with two decimals:
  upstream then writes `Infinity` into the SVG, and naiad does the same.
- Layout: v12's canvas, boundaries (seven cubic segments jittered by mulberry32, `seed` 0
  hashing the render id with Java's string hash), item badges, the confusion ellipse with
  three items and a `+N more` badge, and quadratic transitions between domain centres. The
  viewBox grows over everything drawn, strokes included. Labels are core labels: a label in
  backticks is markdown.
- Theme table: the domain backgrounds, boundary, cliff, arrow, text and label colours, the
  font sizes and stroke widths (`cynefinDomainFontSize`, `cynefinBoundaryWidth`, …), with
  classic light and dark values; redux and neo fall back to classic.
- Core warns `MATH_NOT_RENDERED` and `ICON_NOT_RENDERED` for `$$…$$` and `fa:fa-…` in any
  diagram's labels (see "Inline spans" below).

## Radar charts

`@mermaid-js/diagram-radar` (13.0.0-alpha.1, the version `mermaid@13.0.0-alpha.2` bundles) is a
rewrite of v12's radar chart with a custom layout (`layoutKind: 'custom'`), SVG only.

- The grammar is still v12's Langium grammar (`radar-beta`, `radar-beta:` or `radar-beta :`,
  then titles, accessibility statements, `axis`, `curve` and option lists, comma-separated,
  with no line break needed between statements), lexed in Chevrotain order: keywords first,
  a keyword that starts a longer `ID` gives way to it (`maxi` is a name), but `circle`,
  `polygon`, `true`, `false` and `title` are read as tokens even at the start of a name.
  `NUMBER` has no sign and no exponent. Unlike v12 the parser reports an error and carries on
  at the next line (past the `}` of the curve it was in).
- What v12's DB threw is now an error diagnostic: `RADAR_MISSING_ENTRY` (a curve of named
  values leaves an axis out, v12's message) and `RADAR_NO_AXES` (named values and no axis).
  New warnings: `RADAR_UNKNOWN_AXIS` (one for all entries naming no axis, at the first),
  `RADAR_TICKS_CLAMPED` (more than 32 ticks), `RADAR_CURVE_SKIPPED` (a curve of plain values
  whose count is not the axis count, which v12 skipped silently) and `RADAR_EMPTY_RANGE`
  (`max` equals `min`; v12 drew `NaN`, v13 draws every curve at the centre). They come in that
  order, after the parse's own, and the list is then sorted by position.
- Config: each `radar` key is checked against its schema range (`width` and `height` at least
  1, margins and factors at least 0, `curveTension` 0 to 1); a number may be written as a
  non-blank string. A value it cannot use is the default, with `RADAR_CONFIG_INVALID`; the
  warnings come from the layout, so after the theme's. `useMaxWidth` is off only for `false`.
- Layout: v12's canvas (`width` × `height` inside the margins, radius `min(w, h) / 2`), rings
  `k = 1 … ceil(ticks)` at `radius · k / ticks` (so a fractional `ticks` draws a ring past the
  radius), axis labels at `radius · axisLabelFactor + 4` with v12's anchor and baseline from
  the angle (±0.01), curves through `relativeRadius` (clamped, never `NaN`; a share that
  overflows is the centre), the legend at `¾(w/2 + mR), −¾(h/2 + mT)` from the centre, 20 px a
  row plus a label's extra lines, and the title at the canvas top (`hanging`). Labels are
  measured: `<br>` breaks lines, and a label in backticks (optionally inside double quotes)
  is a markdown string.
- The `viewBox` is the union of everything drawn (the canvas, rings and strokes, spokes,
  labels, curves with their control points, the legend and the title), not v12's fixed
  canvas, and there is no group around the chart. A canvas past a double fails as upstream
  does (`Cannot write the number Infinity into SVG`, `INTERNAL`); a size that only overflows
  when written with two decimals is written as `Infinity`.
- Paints: curve `i` takes slot `i mod 12` of `cScale` (`currentColor` past a shorter palette),
  at `radarCurveOpacity`; the axis, graticule and text colours are read only when something
  uses them, so their aliases are declared only then. The swatch is stroked at the default
  width.
- Upstream sets no node or entry limits. naiad resolves named entries with a map, so a large
  chart stays linear.

## Mindmaps

`@mermaid-js/diagram-mindmap` (13.0.0-alpha.1, the version `mermaid@13.0.0-alpha.2` bundles)
replaces v12's mindmap: v12's grammar and DB rules, a new layout and a new renderer, SVG only.

- The lexer mirrors the start conditions and rule order of v12's `mindmap.jison` on the text
  v12 lexed (comments and directives cut out, CR and CRLF as LF), and maps each token back to
  the source. The parser is recursive descent over the jison rules; unlike jison it reports an
  error and carries on at the next line. Errors: `UNEXPECTED`, `UNCLOSED_SHAPE`,
  `UNCLOSED_ICON`, `UNCLOSED_STRING`, and v12's DB errors as `MINDMAP_SECOND_ROOT` and
  `MINDMAP_DECORATION_BEFORE_NODE`. `NODE_LIMIT` (10,000 nodes) and `DEPTH_LIMIT` (100 levels)
  are errors too, so upstream fails with `SYNTAX`.
- Sections: `colorBy: "depth"` gives a node the section of its tree depth, anything else the
  section of its root branch (v12's), both modulo 11; the root has none.
- Layout: labels are measured as markdown, wrapped at `maxNodeWidth`, and each shape adds its
  own padding (`padding`, read with `config-length.js`; a value it cannot use is the default,
  with `MINDMAP_CONFIG_IGNORED`). Clouds and bangs are arc outlines whose box comes from the
  SVG arc maths. The graph (node spacing 20, rank 40, edge 20, diagram padding `padding`) goes
  to the `tree` engine, core's two-sided tidy tree, by default; the plugin's config layer sets
  `layout: tree`, `cose-bilkent` and `tidy-tree` are aliases of it, `layered` and `dagre` use
  the layered engine, `compass` the compass engine, and ELK or unknown names warn and use the tree.
- Render: no transforms, edges under nodes, edge classes `edge-depth-<parent level + 1>` (the
  raw indent, not the depth) with v12's widths, paints read in upstream's order so the root
  style declares the aliases in that order. Icons are written as text with an
  `ICON_NOT_RENDERED` warning when no icons extension is registered (naiad has none). A canvas
  past a double fails with `Cannot write the number Infinity into SVG` (`INTERNAL`), and a size
  the engine overflows with its `layout: ` message.

## Treemaps

`@mermaid-js/diagram-treemap` (13.0.0-alpha.1, the version `mermaid@13.0.0-alpha.2` bundles)
replaces v12's treemap: v12's grammar (Langium) with recovery, v12's DB rules, a custom layout
that re-implements the d3-hierarchy pieces v12 used, and a new renderer, SVG only.

- The lexer follows v12's Chevrotain rule order (accessibility and title statements, the
  keyword, `classDef`, `:::`, `:`, `,`, indentation, `%%` comments, names, numbers, strings);
  newlines are tokens the parser drops after noting where each line starts. Errors:
  `UNEXPECTED`, `UNCLOSED_STRING`, `UNEXPECTED_CHARACTER`, `UNCLOSED_ACC_DESCR` and
  `STRAY_BLANK`; warnings `TREEMAP_ROWS_ON_ONE_LINE`, `TREEMAP_TRAILING_BLANK`,
  `TREEMAP_CLASSDEF_NEXT_LINE` and `TREEMAP_INVALID_VALUE` (one per parse, at the first value
  that is not a plain number). A class name needs two characters. There is no node or depth
  limit upstream. Every AST id repeats its ancestors' names and is written three or four
  times, so naiad stops with `NODE_LIMIT` past 4,000,000 bytes of ids (deep trees of long
  names); its tree drops without recursion, and classes are looked up by name in a map.
- The tree: a section holds the rows after it up to the first one indented no more than it.
  AST ids are `node:` and the name path, `%`, `/` and `@` percent-encoded, `@n` for a repeat.
  `classDef`s of one name merge, the first one's id kept.
- Config: the lengths (`nodeWidth`, `nodeHeight`, `padding`, `diagramPadding`) must be finite
  numbers of 0 or more (a non-blank string that reads as one counts), else the default with
  `TREEMAP_CONFIG_INVALID`; so must `valueFormat` be a string. `useMaxWidth` is off only when
  falsy, `showValues` only when `false`. `borderWidth`, `valueFontSize` and `labelFontSize`
  are read but unused. A `nodeWidth` past a tenth of the largest double fails with `Cannot
  write the number Infinity into SVG` (`INTERNAL`).
- Layout: the canvas is ten times `nodeWidth` × `nodeHeight` (0 means 960 × 500), a 30 px
  band above it with a title. Sum (weights scaled down past 2^500), a stable sort by value,
  then the golden-ratio squarify with v12's paddings, rounded. Past 20 leaves the complex
  metrics apply. Section labels are bold 12 px, cut with `...` by a binary search over code
  points; leaf labels shrink 1 px at a time from 38 (16) px or the class `font-size`. naiad
  searches long runs by halves to the same size, and hides a label whose class size is
  infinite (upstream never finishes). Labels and values are dropped when they do not fit.
  The bounds are everything drawn, grown by `diagramPadding`.
- Colours: fills come from an ordinal over `transparent` and `cScale0…11` keyed by section
  name (branches first, the hidden root's `''` included), label colours from `cScaleLabel`;
  leaves take their parent's fill. The plugin's theme table adds `cScalePeer0…11`
  (`darkenHsl`/`lightenHsl` of `cScale<i>` by 10%) for section strokes, `treemapTitleColor`
  and `treemapTitleFontSize` (14). Class styles are checked once per class per render.
- `valueFormat`: the `$` forms of v12 (`$0,0`, a `$` specifier with a comma keeping only its
  first `.digits`, other `$x`) over core's d3-format port; a specifier d3 rejects falls back
  to `,`. naiad refuses widths over 100 like a rejected specifier.

## C4 diagrams

`crates/naiad-c4` ports `@mermaid-js/diagram-c4` (13.0.0-alpha.1 in the alpha.3 release): a
hand-written lexer that mirrors v12's jison lexer state by state, a recursive-descent parser
with v12's argument slots (`parser/slots.ts`), the builder, a grid layout, a relation router,
the SVG renderer and text output. Its layout and router are based on Pele's C4 diagram.

- One grammar covers `C4Context`, `C4Container`, `C4Component`, `C4Dynamic` and
  `C4Deployment`; `C4Dynamic` numbers relation labels (`1: `, `RelIndex` sets its own). The
  header is detected word-bounded where the diagram starts.
- The builder keeps v12's quirks as warnings rather than throws: a name v12 reserved
  (`C4_NAME_RESERVED`), a `$alias`/`$from`/`$to` that would move an item (`C4_STRUCTURE_KEPT`),
  a named argument in another slot (`C4_NAMED_ARGUMENT_MOVED`), an `$offsetX` that is not a
  number (`C4_OFFSET_INVALID`). A relation to an alias that is neither an element nor a
  boundary is an error (`C4_UNKNOWN_END`); a boundary cycle is broken at the top level
  (`C4_BOUNDARY_CYCLE`).
- Layout: elements in rows of `c4ShapeInRow` and boundaries in rows of `c4BoundaryInRow`
  inside their parents, parents first; relation labels go where they cover least, and the
  routing work is capped by a budget (past it, the relations left are drawn straight).
- Paint: elements keep v12's per-kind palette (`<kind>_bg_color`, `_border_color`) and
  `UpdateElementStyle`'s colours; the theme table (`c4RelationColor`, `c4BoundaryColor`,
  `c4TitleColor`) is v12's `#444444` in light themes and `lineColor`/`nodeBorder` in dark
  ones. A colour that is not one draws the default with one `C4_COLOR_INVALID` per render.
- Text output lays the diagram out on the cell profile (8 × 16 px a cell) and routes each
  relation with a weighted A* search on the grid, guided by the px route; `c4ShapeMargin` and
  `c4ShapePadding` below a cell's room warn `C4_CONFIG_IGNORED`. Colours, offsets, tooltips and
  accessibility text warn `ASCII_DROPPED`.
- An error message that quotes half of a surrogate pair (an emoji where a statement starts)
  cannot be a Rust string; naiad quotes the whole character, so no parse fixture covers it.
- naiad-only: a text drawing over 16,000,000 cells fails with an internal error.

### c4-beta

alpha.4 adds a second C4 notation (spec #730, `crates/naiad-c4/src/beta`, from
`diagram-c4/dist/beta`): the header `c4-beta` and an optional kind (`context`, `container`,
`component`, `dynamic`, `deployment`), elements `person`, `softwareSystem`, `container`,
`component`, `group`, `deploymentNode` and `infrastructureNode` with `{ … }` bodies, arrows
(`-->`, `<--`, `<-->`, `---`), `:::tags`, `style <kind or tag> key:value, …` (`fill`, `stroke`,
`color`, `line`, `shape:cylinder`), `direction`, `title`, `legend off` and the accessible texts.
The `c4` plugin draws it too (alias `c4beta`); naiad detects it as `c4beta` and reads the
`c4beta` config section, and the `c4` section for lengths and fonts.

- Layout: core's `layered` engine with stepped routes (spacing 80 and 60 px, v12's edge spacing),
  a boundary as a group whose title is its header; headers move aside for relations that pass
  through them. Another `layout` warns `C4BETA_LAYOUT_IGNORED` (`dagre` and `layered` are
  silent). Text output lays out in cells on the engine's grid and drops the legend.
- Paint: the theme's colours, then the styles of an item's kind and tags; text on a style's
  fill switches to the theme's background or text colour below a 4.5 contrast. A refused colour
  draws the theme's and is named in one `C4_COLOR_INVALID`.
- The legend lists the element kinds drawn and the tag styles with a fill or stroke.
- Conformance: the corpus and configured cases, the 904 parse fixtures, and 6,400 generated
  diagrams (SVG, text and warnings) match upstream byte for byte.

## Kanban boards

`crates/naiad-kanban` ports `@mermaid-js/diagram-kanban` 13.0.0-alpha.1 (the version
mermaid 13.0.0-alpha.2 bundles), which keeps v12's grammar and geometry and draws them in
v13's style, as SVG and as text.

- The lexer is upstream's copy of the mindmap lexer plus shape data: `@{` is tried first,
  so an id stops at `@`; inside, quoted runs are tokens of their own. The parser is
  recursive descent over v12's `kanban.jison` and recovers at the next line instead of
  stopping. The DB's errors are upstream's codes `KANBAN_ITEM_WITHOUT_COLUMN`,
  `KANBAN_DECORATION_BEFORE_ITEM`, `KANBAN_DATA_EMPTY` and `KANBAN_SHAPE`; upstream reports
  them, and YAML errors in shape data, as error class `SEMANTIC` (the conformance harness
  treats it as `SYNTAX`).
- Shape data is read as YAML in place (`naiad_core::yaml::parse_yaml_spans`, so a
  diagnostic points into the source) or wrapped in `{ }` when it is not a flow mapping. HTML
  entities in it survive through upstream's placeholders (`ﬂ°°`, `ﬂ°`, `¶ß`); a quoted value
  with line breaks gets `<br/>` between its lines. `ticket`, `assigned`, `priority`, `label`
  and `icon` are read; a non-string `priority` or one that is none of the five
  (case-sensitive) draws no bar and warns once per render (`KANBAN_PRIORITY`, the names as
  JSON strings cut to 60 UTF-16 units).
- `NODE_LIMIT` fires once, at the first item over `maxNodes` (10,000).
- Config: `padding` and `sectionWidth` are `configLengths`, numbers or numeric strings up to
  10,000; `sectionWidth` 0 is the default 200, and a width that leaves card labels less than
  1 to wrap in (under 26 px, or under 26 cells in text output) is raised to that with
  `KANBAN_CONFIG_IGNORED`. Only `useMaxWidth: false` turns scaling off.
- Layout: v12's geometry, with card labels wrapped at `sectionWidth - 25` with core's
  `keepWords` (a word longer than the line is not split; px only). Text output lays out
  again in cells, with lengths of its own and `sectionWidth` divided by 8 px a cell.
- Render: `g.sections` then `g.items`, each column and card a group with `data-id` and
  `data-ast`. Column `k` (from 1) is filled with `kanbanColumn{(k + 1) % 12}` from the
  plugin's theme table (`cScale` lightened, darkened in dark themes). Priority bars are
  red, orange, blue and light blue lines on the card's left edge. `ticketBaseUrl` with its
  first `#TICKET#` replaced links a non-empty ticket through core's URL check. A plain
  assignee is one `<text text-anchor="end">` at the right inset; a styled one is a
  left-aligned label.
- Text output: each column a box with its title on the top border (`┌─ Todo ─┐`), cards as
  boxes inside, labels last. A card's left edge shows its priority: heavy for Very High and
  High, dashed for Low and Very Low, and in the `ascii` charset a tag on the top border
  (`[!!]`, `[!]`, `[-]`, `[--]`). Classes, bold and italic text and ticket links are
  dropped with one `ASCII_DROPPED` warning each.

## Git graphs

`crates/naiad-gitgraph` ports `@mermaid-js/diagram-gitgraph` 13.0.0-alpha.1 (the version
mermaid 13.0.0-alpha.2 bundles): v12's grammar and DB checks, and v12's geometry in a custom
layout of its own (`layoutKind: 'custom'`), drawn in v13's style. SVG only.

- The lexer follows Chevrotain's order as v12's Langium lexer did: the keywords longest first,
  each giving way to a longer `REFERENCE` (`\w([-./\w]*[-\w])?`); `gitGraph` needs a
  boundary after it; `INT` backs off before a `.`. The parser is recursive descent over
  `gitGraph.langium` and recovers at the next line break; syntax errors are `UNEXPECTED`
  (with hints), `UNCLOSED_STRING` and `UNEXPECTED_CHARACTER`.
- The model builder is v12's DB with codes of its own: `GIT_DUPLICATE_ID` is a warning (the
  later commit replaces the earlier); `GIT_BRANCH_EXISTS`, `GIT_UNKNOWN_BRANCH`, the
  `GIT_MERGE_*` and `GIT_CHERRY_PICK_*` checks are errors, in v12's order. Diagnostics are
  not sorted. A commit without `id:` gets `<seq>-` and 7 hex digits of
  `Math.imul(salt, 0x9e3779b1)`, the salt stepping past ids in use or written in the text, so
  ids are deterministic.
- `mainBranchName` is read only when a string, `mainBranchOrder` only when a number. The title
  is the in-text one when non-empty, else the front-matter one. Upstream has no limit; naiad
  stops at 10,000 commits (`NODE_LIMIT`).
- Config: `showCommitLabel`, `showBranches` and `rotateCommitLabel` are on unless `false`,
  `parallelCommits` only when `true`; `titleTopMargin` and `diagramPadding` must be finite
  numbers of at least 0, else `GIT_CONFIG_IGNORED` and the default (25, 8).
- Geometry: every length is in the layout's metrics table or a geometry theme variable
  (`gitCommitRadius`, `gitLaneShift`, the branch label padding, radius and shifts,
  `gitArrowWidth`), which the plugin's theme table sets per family: classic, redux (smaller
  bullets, padded square label boxes, 2 px arrows, every branch in the node colours) and
  neo (classic geometry with the node colours). Branch label boxes that would overlap push
  the next lane out by 10 px. Arrows that pass commits of the branch in the way are
  rerouted through a free lane (`findLane`, its state kept across arrows). The bounds are
  everything drawn, with transforms applied, padded by `diagramPadding`; the title is
  centred over them, its baseline `titleTopMargin` above 0.
- Paint: 8 colour slots (7 after slot 0 with a `borderColorArray`), lane colours from the
  `git`, `gitInv` and `gitBranchLabel` palettes, with `gitNodeColors` and `gitPaletteColors`
  flags. The cherry-pick ink is `gitCherryPickInk` (white, black on dark themes), the branch
  line `commitLineColor` or `lineColor`.

## Info diagrams

`@mermaid-js/diagram-info` (ported in `crates/naiad-info`) prints the version of the `mermaid`
package that renders it. Note that `mermaid@13.0.0-alpha.2` ships `diagram-info` 13.0.0-alpha.1;
the drawn version is `mermaid`'s, `v13.0.0-alpha.2`.

- The detector is v12's `/^\s*info/`, so `information` is detected as info and then fails to
  lex (`UNEXPECTED_CHARACTER`): the keywords `info` and `showInfo` must be followed by `%%`,
  white space or the end. The grammar is v12's `NEWLINE* info NEWLINE* (showInfo NEWLINE*)?
  ((accDescr | accTitle | title) EOL)*`; anything else is a syntax error, reported per line.
- The lexer is pie's with pie's own rules (`:`, numbers, strings) taken out, run on v12's
  source view. `accDescr {` without its `}` is `UNCLOSED_ACC_DESCR`.
- The model keeps `showInfo`, the title (the in-text one, else the front matter's; drawn
  nowhere) and the accessibility texts, which become the root's `<title>` and `<desc>`.
- Layout: `v<version>` centred at (100, 40) in 32px type on v12's 400 × 100 canvas, which grows
  to hold the text's measured width, ascent and descent; the viewBox is that box, with its
  width and height rounded up. The info diagram has no config section and no theme table: it
  reads `textColor` and `fontFamily`.
- Text output (`format: 'ascii'`) is the version line alone.

## Ishikawa diagrams

`@mermaid-js/diagram-ishikawa` 13.0.0-alpha.1 (in Mermaid 13.0.0-alpha.3), ported in
`crates/naiad-ishikawa`. It is v12's fishbone with a v13 lexer and parser, and its own layout,
renderer and text output.

- Detection: `/^ishikawa(?:-beta)?\b/i` at the diagram start, so `ishikawa-betax` is an
  ishikawa diagram and `ishikawas` is not.
- The lexer replays v12's `ishikawa.jison` (copying kanban's source mapping): no start
  conditions, `\s*%%.*` first, the keyword wherever a token starts, `[\s]+[\n]` back to the
  last line break of a blank run, then one line break, blanks, or the rest of the line. The
  parser is the jison grammar: `stop` takes at most one blank or comment line, so blank lines
  pair up, and a line after an even number of them (an odd number right after the header) is
  an `UNEXPECTED` error, with a hint naming the pairs. A line starting with the keyword is an
  error too. Unlike jison it reports every bad line.
- The model is v12's DB: the first line is the effect; the first cause's indent is the
  baseline and a cause's level is `max(1, indent − baseline + 1)`. Warnings: `ISHIKAWA_EMPTY`
  (no effect and no error) and one `ISHIKAWA_INDENT_CLAMPED` per parse naming up to ten causes
  indented less than the first. naiad keeps the causes flat (indices), as chains may run
  thousands deep; upstream walks them with loops too.
- Config: `useMaxWidth` (a boolean, else true) and `diagramPadding` (a finite number or a
  non-blank numeric string, `Number()`-read so `"0x10"` is 16, at least 0, else 20). Nothing
  warns. No theme table: it reads `lineColor`, `mainBkg`, `textColor`, `fontFamily` and
  `fontSize`.
- Layout: v12's geometry in `ISHIKAWA_METRICS` with two fixes: a cause's bone is long enough
  that its box clears the spine, and a pair whose boxes reach over the head starts further
  left. Labels use core's label layout with `keepWords` (v12 never split a word); the head is
  14px weight 600 wrapped at 110 × 14 / 16, sub-causes wrap at 144 × fontSize / 16, causes
  never. The bounds are the union of everything drawn, strokes included, plus the padding.
- Render: the root's `<title>` is the front-matter title, else the effect as one line. Bones
  are `edge` outlines (`<line>`, so line hops never apply), each with a filled triangle for its
  arrowhead (none for a bone of no length); sub-cause labels are right-aligned in their box.
- Text output: the effect in a box, the causes below as a `tree(1)` outline hanging from a tee
  under the effect's first column; bold and italic text is dropped with one `ASCII_DROPPED`.
  An empty body is its title alone, or nothing.

## Event models

`@mermaid-js/diagram-eventmodeling` 13.0.0-alpha.1 (in Mermaid 13.0.0-alpha.3), ported in
`crates/naiad-eventmodeling`. It keeps v12's Langium grammar with a hand-written lexer and
recursive-descent parser, and has its own layout and renderer. SVG only.

- Detection: `eventmodeling` at the diagram start, no boundary and case-sensitive, so
  `eventmodelingX` and `eventmodeling-beta` are detected and then rejected by the parser.
- The text the lexer reads is core's source view with the `%%` comment lines kept (v12's DB
  set `preserveCommentsWhenParsing`): the view is taken of a copy whose comment `%`s are
  replaced, and its text read back from the source. Tokens follow Chevrotain's order: word
  keywords only as whole `[_a-zA-Z]\w*` runs (`tf01` is a name), `eventmodeling` only before
  `%%`, white space or the end, `EM_FID` one to three digits, inline data greedy to the last
  closer of its kind on the line, then a data block (`{`, a line break, up to a `}` that
  starts a line, so an indented closing `}` does not close it). `title`, `accTitle:` and
  `accDescr` need a blank before them on their line: at a line start they are names, and the
  parser says so in its hint.
- Statements need no separators (`eventmodeling tf 01 ui A tf 02 cmd B` is two frames).
  Errors: `UNEXPECTED` (`Expected X, got Y; hint.`), `UNCLOSED_STRING`, `UNCLOSED_DATA`,
  `UNEXPECTED_CHARACTER`, and `EVENTMODELING_DUPLICATE_FRAME` (v12's thrown error). The
  parser recovers at the next statement keyword that is followed by what it takes. Warnings,
  one per kind at its first case: `EVENTMODELING_INVALID_SOURCE` (v12's validator rules),
  `EVENTMODELING_UNKNOWN_SOURCE` (no such frame, or a later one), `EVENTMODELING_UNKNOWN_DATA`
  and `EVENTMODELING_UNKNOWN_FRAME`. None of them changes the drawing.
- Values: `title`, `accTitle` and `accDescr` as the common Langium converter reads them;
  data is the text between its braces or quotes with tabs expanded to stops of 4, blank first
  and last lines dropped, trailing blanks trimmed and the common indent removed. Text is
  shown as written: `#name;` codes decode, `&`, `<` and `\` stay literal.
- Structure: v12's bands (UI/Automation at 0, Command/Read Model at 100, Events at 200), one
  more lane per namespace (the first part of a two-part name) in each band. A frame with
  `->>` sources gets a relation from each earlier (or the same) frame it names, the first
  `->>` naming it giving the AST id; one without gets an inferred relation from the nearest
  earlier box in another lane, except the first frame and `rf` frames. A `[[ref]]` to a
  defined block (the first of that name) wins over inline data.
- Layout: text in the theme's font at weight 400, the name bold and the data mono, both
  wrapped at 430 (data lines one by one, keeping their indent, up to 215); lines past a box
  of 750 are left out. Boxes: text plus 2 × 10, clamped to 80–450 by 80–750, plus 2 × 10,
  placed from x 250, each `previous right − 70` or right of its lane's last box plus 10.
  Lanes: `max(70, tallest) + 30` high, 10 apart, as wide as the boxes plus 15. Relations run
  from ⅔ across the source to ⅓ across the target between lanes, edge to edge along a lane,
  and over the top right corner for a self loop; the arrowhead is a 10 × 7 polygon.
- Config: `padding` (30; a number or a non-blank numeric string, at least 0 and finite times
  4) and `useMaxWidth` (a boolean); anything else is the default with
  `EVENTMODELING_CONFIG_INVALID`. `rowHeight` is in the schema and read by nothing. The theme
  table is v12's 14 `em*` variables (only the classic dark themes change them) and the new
  `emTextColor`.

## Tree views

`@mermaid-js/diagram-treeview` 13.0.0-alpha.1 (in Mermaid 13.0.0-alpha.3), ported in
`crates/naiad-treeview`. It keeps v12's `treeView-beta` grammar and box-drawing pass with a
hand-written lexer and recursive-descent parser, v12's row layout and drawing, and adds a text
form. The v12 port it replaces matched 0 of the v13 renders (new root, theme table, warnings).

- Detection: `treeView-beta` at the diagram start, case-sensitive, no boundary.
- Box drawing: v12's pass still runs first, on the lexed text, when a line's `trim()` is
  `treeView-beta` and a later content line holds a box glyph (`├└│─` and the heavy `┣┗┃━`).
  Tabs count four columns, the segment width is the column of the first branch glyph past
  column 0 (else 4), a branch line becomes `round(col / width) + 1` indents of four spaces.
  Columns are v12's, so an entity (`#name;`, `#123;`) before a glyph counts as long as v12's
  placeholder for it. Rejected lines are now diagnostics (`BOX_EMPTY_NODE`,
  `BOX_UNEXPECTED_INDENT`) with ranges in the source, not a thrown error.
- Tokens in Chevrotain order: `accDescr`, `accTitle`, `title`, the annotations ` :::class`,
  ` icon(pack:name)` and ` ##description`, `INDENTATION` (`[ \t]+`), a quoted name, a bare
  name up to an annotation or the line end. Line breaks end nothing: a node may follow another
  on its line, an annotation may sit on the next line, and the blank at the end of a line is the
  next node's indent. Each case is accepted with a warning (`TREEVIEW_NODES_ON_ONE_LINE`,
  `TREEVIEW_ANNOTATION_NEXT_LINE`, `TREEVIEW_TRAILING_BLANK`), and a first name starting with
  `title` (`title.txt`) is read as a title with `TREEVIEW_NAME_READ_AS_TITLE`. Errors:
  `UNEXPECTED` (`Expected X, got Y`, quoting at most 24 UTF-16 units), `UNCLOSED_STRING`,
  `UNCLOSED_ICON`, `UNEXPECTED_CHARACTER`; after one the parser skips to the next token that
  starts a line. Diagnostics come out sorted by start.
- Values: names keep their blanks; `#name;` codes decode in names and descriptions, `&`, `<`
  and `\` stay literal. A node's level is its indent length in UTF-16 units, nested by v12's
  `addNode` stack (uneven indents nest by length). Ids are the name path with `%`, `/` and `@`
  percent-encoded and `@n` for a repeated path. The title (in the text, else front
  matter's) is read but not drawn.
- Config (`treeView`): `rowIndent` 10, `paddingX` 5, `paddingY` 5, `lineThickness` 1,
  `showIcons` false, `defaultIconPack`, `filenameIcons`, `extensionIcons`, `useMaxWidth`. A key
  that does not read falls back to its default with one `TREEVIEW_CONFIG_INVALID` warning
  (`treeView.paddingX is true, not a number of 0 or more; using the default 5`); numeric strings read.
  The label font size is the theme's `treeViewLabelFontSize`.
- Layout is v12's: the virtual root row `/` first, rows `labelHeight + 2 * paddingY` high
  stacked in preorder, labels at `depth * (rowIndent + paddingX) + paddingX` (plus icon 14 and
  gap 4 with an icon), a branch into each row and a stem per directory down to its last child.
  Descriptions start 16 past the widest label; a `highlight` row draws a box with radius 3
  inset 1 to 8 past the width so far, which then grows by the box plus 2. The viewBox is not
  rounded.
- Icons: `icon(…)`, then `filenameIcons`, `extensionIcons` (lower-cased, with or without the
  dot), then the built-in `folder` and `file`, which v13 draws itself as glyphs scaled from 24.
  naiad has no icons extension: any other icon leaves its slot empty and the render warns
  `ICON_NOT_RENDERED` once, listing the names.
- Text output (`renderAscii`): `tree(1)` style from the first real row with no `/` row,
  `├── `/`└── ` and `│   `, directories keep their `/`, descriptions two cells past the longest
  line, a highlighted row marked in a one-cell gutter, `roomy` adds a connector line between
  rows. Names are written bare or quoted so the text parses back to the same tree. Icons,
  classes other than `highlight` and accessibility text warn `ASCII_DROPPED`.
- naiad matched upstream byte for byte on the corpus (SVG and text), 485 parse cases and 6,000
  generated trees (SVG, warnings, text and text warnings).

## Wardley maps

`@mermaid-js/diagram-wardley` (13.0.0-alpha.1, the version `mermaid@13.0.0-alpha.2` bundles)
rewrites v12's wardley map: a hand-written lexer and recursive-descent parser that keep the
Langium grammar's tokens, then `normalise` (v12's `populateDb` order), a custom layout and an
SVG renderer. `crates/naiad-wardley` ports it file by file. The plugin id is `wardley`, the
header and the config section are `wardley-beta`, so the facade maps the id to that section
for front matter, `%%{init}%%` and the section's `theme`.

- The lexer keeps Chevrotain's first-match order: keywords have no word boundary
  (`notebook` is `note` and the name `book`), `STRATEGY` matches the start of a longer name,
  and a name runs over blanks into the next word (`Cup of Tea`). An unquoted name is ASCII
  letters, digits, `_`, `-`, `&` and parentheses; anything else must be quoted. Coordinates
  are decimals (`1.0`, not `1`) in `[visibility, evolution]`, read as fractions up to 1 and
  as percentages above; outside 0 to 100 is `WARDLEY_OUT_OF_RANGE`, an error.
- Messages are `Expected X, got Y; hint.` from the parser's expected-token table (at most five
  names). A pipeline block recovers inside its braces (`UNCLOSED_PIPELINE`). An anchor takes no
  `label`; a pipeline needs at least one component and a declared parent
  (`WARDLEY_UNKNOWN_PARENT`, an error).
- Warnings, each code once, at its earliest place, then all diagnostics sorted by start:
  `WARDLEY_COORDINATE_AMBIGUOUS` (a value between 1 and 2, read as a percentage),
  `WARDLEY_UNKNOWN_TARGET` (`evolve` of an unknown node), `WARDLEY_LINK_DROPPED` (an end
  that names no node, or a link from a node to itself; the layout adds it for ends at the same
  place only when the parse raised none), `WARDLEY_PIPELINE_REPLACED` (a second pipeline for
  a parent). Links resolve names by id, then by the first label; a later `evolve` of the same
  node replaces the earlier one; only the first `annotations` box counts.
- Config: null values are unset. A length is a finite number or a numeric string in range,
  else its default with `WARDLEY_CONFIG_INVALID` (once per key); `size [w, h]` beats `width`
  and `height`; `useMaxWidth` and `showGrid` are JavaScript truthiness. Custom stage
  boundaries outside 0 to 1 are clamped (`WARDLEY_STAGE_CLAMPED`). A number that is not finite in the SVG is
  upstream's `Cannot write the number … into SVG`, naiad's `Error::Internal`.
- The renderer reads its paints from the theme table in a fixed order (the ones a map does not
  use are skipped) and draws labels with the theme's font.

## Railroad diagrams

`@mermaid-js/diagram-railroad` is one plugin, `railroad`, with the aliases `railroadEbnf`,
`railroadAbnf` and `railroadPeg`: four notations (`railroad-beta`'s function calls, EBNF,
ABNF, PEG), each with its own lexer and recursive-descent parser onto one model of v12's
seven node kinds. All four read the one `railroad` config section, and all have a text form.

- Detection is v12's four regular expressions in order: the header in either case and with no
  word boundary (`railroad-betax`, `RAILROAD-EBNF-BETA`), on the body as written and then
  with the directives cut out (`rail%%{init: {}}%%road-beta`). The grammars' keywords do
  care about case, so those fail in the parser.
- The parsers report the first error of a rule and resume at the next one; a rule that does
  not parse is left out. A rule defined twice is drawn twice (`RAILROAD_DUPLICATE_RULE`
  warns), its second AST id `rule:<name>@2`. Expressions deeper than `maxDepth` (100)
  fail with `DEPTH_LIMIT`; groups that add no level (`((a))`) are counted against a stack
  guard of 500. naiad boxes the parse tree's nodes so that 500 groups take about 300 KB of
  stack in a release build (Elixir's dirty schedulers have 320 KB).
- The layout is v12's renderer with the drawing taken out, plus D514: a choice's branch
  closer than `2 × arcRadius` to the main line moves out to it (a branch on the line, within
  1e-6, stays), and a bypass or loop sits `max(2r, verticalSeparation)` from its element. An
  empty diagram is 200 by 100. The viewBox is the box around everything drawn, stroked parts
  grown by half the stroke width; the root carries `font-family`, `font-size` and
  `stroke-width`, and a diagram without rules closes the root as `<svg …/>`.
- Config: a length is a number or a string through `parseFloat`, finite, from 0 up to (not
  including) 10,000, else the default; a colour passes core's `checkColor` (trimmed), a font
  family core's style check; anything unusable is named in one `RAILROAD_CONFIG_INVALID`
  warning. The config's colours beat the theme's `railroad*` variables; only the colours of
  kinds the diagram draws are read (so `auto` declares no special colours without a special).
  `compactMode`, `showMarkers` and the `comment*` colours are accepted and unused.
- Text output lays the diagram out again on cell tables (`RAILROAD_CELL_METRICS`, the
  `ascii.padding` preset's lengths, a box one cell wider than its text) with its own main-line
  guard, then draws track as arms that join into tees and rounded corners. Terminals are
  rounded (`/` and `\\` corners in the `ascii` charset), specials dotted. It warns
  `ASCII_DROPPED` for colours or fonts set, for lengths set to other than the defaults, and for
  `accTitle`/`accDescr` (an empty statement counts).

## Use case diagrams

`crates/naiad-usecase` ports `@mermaid-js/diagram-usecase@13.0.0-alpha.3` (lexer, recursive
descent parser, builder, JSON reader, layout, render, ascii). It replaced naiad's Mermaid 12
port.

- Detection is `usecase-beta` followed by whitespace or the end. The parser keeps v12's
  grammar (actors, use cases in `()`/`[]`/quotes, `systemBoundary … end`, notes, `json`
  tables, `@{ … }` metadata, `:::` classes, `<<stereotypes>>`) and recovers per statement.
  The only upstream limit is the JSON nesting depth (`DEPTH_LIMIT`, 500).
- Layout is core's layered engine (the px profile for SVG, the cell profile for text), with
  boundaries as compound nodes. Notes then get a second pass (`placeNotes`): when a
  note ends up away from its target, the graph is laid out again with those notes' lines
  turned round, and the layout with fewer notes away wins. In SVG, edge ends on an oval use
  case are moved from its box onto the ellipse afterwards.
- Config lengths (`wrappingWidth`, `minNodeWidth`, `nodeSpacing`, `rankSpacing`,
  `diagramPadding`) and the font keys are read in that order; a value the layout cannot use
  falls back with `USECASE_CONFIG_IGNORED`. `colorScheme: rotate` paints actors and use
  cases through the theme's `bkgColorArray`/`borderColorArray` palettes with the theme DSL's
  `slot(palette, n, fallback)`, which naiad's core had not needed before.
- Icon actors (`icon: "…"`) draw their frame alone and warn `ICON_NOT_RENDERED` once.
- Text output draws actors as stick figures, use cases as rounded boxes with `(` `)` sides
  (`[` `]` and square corners for rectangles) and boundaries as frames. Routes are the
  layered engine's stepped routes repaired with core's `repairRoutes`; relationships without a
  free lane warn `ASCII_ROUTE`. `ASCII_DROPPED` warns once per kind, in this order: styles and
  classes, bold and italic text, business marks and icon, hollow and awesome actors, edge
  animation, the config keys text ignores, and accessibility text.

## Grid layout (`@mermaid-js/layout-grid`)

`layout: grid` is a package of its own upstream, registered with `registerLayoutLoaders`; naiad
always has it (`naiad_core::layout::grid`, ported file by file from 13.0.0). The goldens are
generated with the package registered.

- Any graph diagram may pick it. Nodes and groups take a cell (`row`, `column` from 1, and
  `horizontalAlign`, `verticalAlign`) from `grid.placements` by the id as written, and in
  flowcharts, swimlanes and agentflows from `A@{ row: 1, column: 2 }`. The rest fill free cells
  in source order. Without `layout: grid` the keys change nothing.
- `grid` is not a key of core's config tree. `conformance/tools/config.mjs` adds the package's
  config fragment, so a source that sets `grid` without the layout gives no
  `CONFIG_UNKNOWN_KEY` in naiad (upstream warns while the package is not registered).
- Errors: `GRID_INVALID_COORDINATE`, `GRID_CELL_ALIGNMENT_CONFLICT` and `GRID_ROUTE_NOT_FOUND`.
  Warnings: `GRID_PLACEMENT_UNKNOWN_ID`, `GRID_PLACEMENT_EXTRA`, `GRID_ROUTE_THROUGH_LABEL` and
  `GRID_ROUTE_BUDGET_EXHAUSTED`.
- The router has budgets (`Limits`), so a large graph draws straight lines for what it did not
  route rather than taking long.
- Pins (`A@{ x: 40, y: 120 }`) are read by no engine Mermaid ships (naiad's own `pinned`
  layout does, see `docs/layouts.md`): `LAYOUT_PIN_IGNORED`, and `LAYOUT_PORT_IGNORED` for edge ports outside the layered engine.
- Checked on 500 random graphs (`conformance/engine/grid.json`) and on about 15,000 generated
  drawings of every graph diagram with random `grid` sections.

## Swimlane layout (`layout/swimlane`, and `swimlane-beta`)

v13 has no swimlane plugin: `swimlane-beta` is a flowchart whose default layout is core's
`swimlane` engine (`src/layout/swimlane/`, ported file by file into
`naiad_core::layout::swimlane`), and whose config sections are `[swimlane, flowchart]`. The
SVG of a `swimlane-beta` diagram is the SVG of the same text as a flowchart with
`layout: swimlane`. naiad's v12 port (`naiad-swimlane`) is gone.

- `swimlane` is a peer of `layered`: every graph diagram may pick it (mindmap and
  architecture too) with no warning. Text output warns `ASCII_DROPPED` for any layout but
  `layered` or `dagre` and draws the layered layout.
- Lanes are the flowchart's top-level subgraphs (`layout.groups` whose flow view has no
  parent), plus the default lane `__swimlane_default__` the engine makes for nodes outside
  any lane; lanes the engine made are drawn first, with paint slot `subgraphs.len() + k`.
  `SWIMLANE_SHARED_NODE` and `SWIMLANE_NESTED_LANE` are warned at layout. The parser model
  gains `listed` on a subgraph, set only when a member is kept by an earlier subgraph outside
  it.
- Config: the `swimlane` section's `ignoreCrossLaneEdges`, `optimizeRanksByCrossings` and
  `automaticLaneOrdering` are read by truthiness. `hopStyle(config, layers, section)`: a
  shared `lineHops: false` the author set turns hops off; else the section's own `lineHops`
  the author set, then the shared key, then the section default (`arc` for swimlane). The
  section is the aliased layout name, for graph diagrams only.
- A section chain (`[swimlane, flowchart]`): `directiveConfig` sends each `%%{init}%%` key to
  the first section whose key tree has it, else to the last; `resolveAppearance` resolves the
  keys both schemas share (`layout`, `look`, `theme`, `useMaxWidth`, `useWidth`) per layer,
  first defined value wins, and writes them into every section; `theme` and `layout` must be
  strings and land at the top level too.
- Cost: upstream's router and clean-up passes are far from linear. A dense graph of 50 nodes
  and 100 labelled edges takes upstream 54 s (about 5 minutes at 100 nodes); naiad takes 0.3 s,
  with the same output (the rail-channel pass counts the crossings a candidate changes rather
  than all of them). Dense graphs still grow fast (10 to 25 s at 300 edges), so naiad stops
  at 200 nodes (a labelled edge's label counts as a node) and 120 edges with the layered
  engine's limit diagnostics.

## Agentflow diagrams (`@mermaid-js/diagram-agentflow`)

v13's agentflow plugin (`13.0.0-alpha.1`, shipped with mermaid 13.0.0-alpha.3) replaces
v12's jison grammar with a hand-written lexer and parser that keep v12's behaviour, and lays
the diagram out with core's layered engine through a copy of flowchart's builder.

- The parser reports v12's quirks as diagnostics: a multi-line `@{ … }` body that fails as
  block YAML is retried once without the commas that end its lines
  (`stripLineTrailingCommas`); a flow nesting that would close a cycle is refused with
  `CONTAINMENT_VIOLATION` at the inner opening; `connectors` is a reserved id, drawn nowhere.
  `click … callback` warns `CALLBACK_IGNORED` (last, after the sorted diagnostics).
- Collapsed flows (`@{ view: collapsed }`) are drawn as cards (`rect.flow-collapsed`, a
  dashed separator in `flowContainerStroke`, three dots); everything inside is hidden and
  edges to hidden ends are redirected to the outermost collapsed flow. An edge whose two
  distinct ends fold into one card is dropped; an authored `x --> x` is kept.
- Lengths come from three places: the `agentflow` section (spacing, wrapping, least width,
  padding, title margin), `flowchart.padding` (node padding, which the theme's paddings are
  multiples of) and `flowchart.subGraphTitleMargin` (room around a flow's title). Any of
  them that is not a number from 0 below 10000 (or a numeric string) is the default with
  one `AGENTFLOW_CONFIG_INVALID` warning per key; `titleTopMargin` is read only when the
  front matter has a title.
- Upstream's config has no `flowchart.curve` unless something sets it; naiad's `Options`
  holds `rounded`, which the facade passes on as unset, so an explicit `curve: rounded`
  draws curved routes where upstream draws stepped ones with rounded corners (and text
  output does not warn about the curve), as for requirement diagrams.
- After layout every route end is moved onto the outline of the shape it meets
  (`endsOnOutlines`); an edge between a flow and one of its members runs straight out of the
  member to the nearest side of the frame. Text output keeps the routes on the grid.
- Colours: under a palette theme each node kind has a slot of `borderColorArray` /
  `bkgColorArray` (tool 0, task 1, decision 2, input 3, refdoc 4, connector 5, action 6) and
  the flows cycle the slots after them in declaration order; frames are unfilled otherwise.
- Text output fits `ascii.maxWidth` like flowcharts, and warns `ASCII_DROPPED` for styles,
  curves, emphasis, animation, links and SVG-only options (naming the keys).
- naiad matches upstream byte for byte on the corpus, the configured cases and 2,500
  generated diagrams (SVG, text and warnings), and on 697 parse fixtures.

## Markdown labels (Mermaid 12, for experimental diagrams)

Mermaid 12 draws kanban, mindmap and block labels as HTML: `createText` runs
`markdownToHTML` (`src/rendering-util/handle-markdown-text.ts`) over `marked.lexer` (marked
16.3.0, `gfm` on, no extensions) and writes the result into a `<span>`. `crates/naiad-marked`
ports both.

- `markdownToHTML` keeps paragraphs (`<p>`), `strong`, `em`, inline and block `html` and
  escapes (their text); text has `\n *` turned into `<br/>` (and spaces into `&nbsp;` with
  `markdownAutoWrap: false`); every other token (headings, lists, code, links, tables, ...)
  is written as its raw source, and `space` tokens as nothing.
- The rules are marked's own regular expressions, dumped by
  `conformance/experimental/tools/marked-rules.mjs` and translated to fancy-regex at run time
  (JavaScript's `.`, `\s`, ASCII `\w`, `\d` and `\b`; rules that start with `^` are run
  anchored). They are compiled once per process. Lexing follows marked's lexer step by step,
  including its UTF-16 arithmetic on lengths (`maskedSrc.slice(-src.length + lLength)` and
  the emphasis delimiter runs), the inline queue, `inLink` and reference definitions.
- Checked against marked on `conformance/experimental/marked/cases.json` (hand-written labels
  and 3,000 generated ones, written by `tools/marked.mjs`); about 1 in 150,000 generated
  labels differs, all with an escaped character past U+FFFF (`\😀`), where marked splits
  surrogate pairs.
- naiad's own limits: each regular expression may backtrack 2,000,000 steps, nesting is at
  most 64 deep, labels over 10,000 bytes are not read as markdown, and a `Marked` has a work
  budget (20,000,000 units by default); past any of them `to_html` returns `None` and the
  caller draws the label as plain text.
- Around marked, `labelHelper` and `createText` clean the label with `sanitizeText`
  (DOMPurify, twice at the default security level, the second time with `<style>`
  forbidden) before and after `markdownToHTML`, decode entities and replace `fa:fa-…` icon
  codes, and the browser then reads the HTML in the label's `<span>`. `naiad_marked::html`
  ports that: an HTML tokenizer and tree builder (a document's head, which takes leading
  scripts, styles and the white space after them along, raw text and RCDATA elements,
  script data escapes, all named character references, implied end tags, the adoption agency
  and the reconstruction of formatting elements; tables and `<select>` are read as ordinary
  elements) and DOMPurify's element, namespace and `_isUnsafeNode` checks with its default
  lists. Text without `<` is returned as it is, as DOMPurify does. Checked against jsdom and
  DOMPurify on `conformance/experimental/marked/labels.json` (`tools/labels.mjs`: hand-written
  labels and 3,000 generated ones; about 40,000 more generated ones matched too).

## Architecture diagrams

`@mermaid-js/diagram-architecture` 13.0.0-alpha.1 (in Mermaid 13.0.0-alpha.3), ported in
`crates/naiad-architecture`. It replaces v12's Langium grammar, cytoscape and fcose with a
hand-written lexer and recursive-descent parser, a normaliser with v12's DB checks as
diagnostics, `prepare` (sizes the model into a `LayoutGraph`) and core's `compass` engine
(see "Compass layout"). The v12 port it replaces (and `naiad-fcose`) is gone.

- Plugin: `{ id: 'architecture', layoutEngine: { default: 'compass' } }`, SVG only. The
  root `layout` picks the engine: `layered`/`dagre` lay out with the layered engine, any other
  name warns `LAYOUT_UNKNOWN` ("using the built-in compass engine") and uses `compass`.
- Detection is v12's `/^\s*architecture/` (case-sensitive, no boundary) on the text with
  directives cut out, so `archi%%{init: {}}%%tecture-beta` is detected; the parser then wants
  `architecture-beta`.
- Tokens keep Chevrotain's first-match order (`Lambda` after `:` is the side `L`), keywords
  need no boundary unless a longer id follows, `--`/`-` beat YAML front matter only after the
  header. Errors: `UNEXPECTED` (with the rule's expected tokens), `UNEXPECTED_CHARACTER`,
  `UNCLOSED_STRING`, `UNCLOSED_LABEL`, `UNCLOSED_ACC_DESCR`; diagnostics come out sorted.
- The normaliser runs groups, services, junctions, edges, then alignments, as v12's
  `populateDb`, and turns v12's throws into errors (`ARCHITECTURE_DUPLICATE_ID`,
  `ARCHITECTURE_UNKNOWN_ID`, `ARCHITECTURE_UNKNOWN_PARENT`, `ARCHITECTURE_PARENT_NOT_GROUP`,
  `ARCHITECTURE_SELF_PARENT`, `ARCHITECTURE_GROUP_EDGE_END`,
  `ARCHITECTURE_GROUP_EDGE_SAME_GROUP`) and warnings (`ARCHITECTURE_ALIGN_*`, one
  `ARCHITECTURE_GROUP_EDGE_UNGROUPED` for all `{group}` ends outside a group).
- Config (`architecture`): `iconSize` 80 and `padding` 40 through `config-length.js` (numbers
  or numeric strings up to 10,000, read `iconSize` first; another value warns
  `ARCHITECTURE_CONFIG_IGNORED`); `fontSize` and v12's fcose keys are accepted and unread.
  Labels use the theme's `fontFamily` and `fontSize` at weight 400.
- Edges name their sides (`db:L -- R:api`); `prepare` hands them to the engine as
  `EdgeSides`, `{group}` ends as `EdgeBorder`, and `align row|column` lines as `AlignHint`s.
- Drawing: services as the icon square with the title below, junctions as an invisible box,
  groups as a dashed border (`archGroupBorderWidth` 2, dash 8) with an icon and a start-anchored
  title band; edges `archEdgeWidth` 3 in `archEdgeColor` with arrowheads in
  `archEdgeArrowColor` (both `lineColor`), labels at the point halfway along the line. An
  arrowhead is shrunk so its base stays on its own end segment (half of it when a two-point
  line has a head at each end; `ARCHITECTURE_ARROW_SHRUNK`); an edge the engine routed no
  line for is left out (`ARCHITECTURE_EDGE_NOT_DRAWN`).
- Icons: v13 draws v12's built-in `mermaid-architecture` pack itself (`database`, `server`,
  `disk`, `internet`, `cloud`, `blank`, and the `?` square for anything else) scaled from 80.
  naiad has no icons extension, so another name draws the `?` square and the render warns
  `ICON_NOT_RENDERED` once, listing the names. Icon text is wrapped to the square less 1 px,
  cut to the lines that fit, the last kept line ending in an ellipsis.

## Block diagrams

`crates/naiad-block` ports `@mermaid-js/diagram-block@13.0.0-alpha.3` (lexer, recursive-descent
parser, builder, px layout, render, ascii). It replaced naiad's Mermaid 12 port.

- Detection is `/^\s*block(-beta)?/`, so `blocks` is detected and fails to parse. The plugin has
  no theme table; it paints with core's aliases and `borderColorArray`/`bkgColorArray` slots
  for composites, numbered in declaration order.
- The parser keeps v12's `block.jison` rule for rule but recovers per statement (to the next
  statement on a later line); nesting is a stack of open composites. Composites deeper than
  `maxDepth` (100) report `DEPTH_LIMIT` once and the parse carries on, so the model can nest as
  deep as the source: naiad drops `Block` without recursion. Limits: 10,000 blocks
  (`NODE_LIMIT`), 5,000 edges (`EDGE_LIMIT`).
- The builder is v12's DB with v13's fixes: a later mention merges into the first, a chain
  declares every block and draws every edge, `class` and `style` apply to ids declared later.
  `columns 0` reads as `auto` and `:0` as `:1` (`BLOCK_SIZE_INVALID`); a span is cut to 1,000
  columns and a `space` to 100,000 cells (`BLOCK_TRUNCATED`); `style` on an undeclared id warns
  `BLOCK_STYLE_UNKNOWN`. AST ids are `block:<id>` and `edge:<a>-><b>`, `@2`, `@3` on repeats.
- Layout: every leaf at its shape's natural size, then v12's grid (`setBlockSizes`, which sizes
  a block at depth d 2^d times; v13 caps a block with children at 16 sizings, which keeps it
  linear), then the edges, straight between the centres and clipped at the outlines, a
  self-loop a cubic to the top right. v12's falsy tests (`!node.w`, `|| 0`) are kept.
  naiad stops past 1,000,000 grid cells (spaces repeat a cell) with an internal error.
- Config: `useMaxWidth` (only `false` turns it off) and `padding` (8): not a finite number of 0
  or more is 8, over 1,000 is 1,000, with `BLOCK_CONFIG_INVALID`. Text output ignores it.
- Text output lays the model out again in cells (`ascii/grid.ts`): one column width per
  container (its widest child's, labels cut at 40 cells), rows as tall as their tallest child,
  frames grown to hold their widest row. Edges are routed in model order by an A* search
  (`ascii/route.ts`) with turn, frame and crossing costs, in windows of 4 and 12 cells around
  the two boxes and then the whole board, at most 200,000 states each; a self-loop tries pairs
  of sides; an edge with no free route is drawn as a knee and warns `ASCII_ROUTE`. The search
  bookkeeping is arrays for a window of up to 500,000 cells and a map past that (same result),
  and naiad refuses a board over core's 16,000,000 cells. Labels go on a straight run of their
  own line, else on free cells within 10 of its middle. Warnings: `ASCII_DROPPED` for styles
  and for bold or italic text, `ASCII_SHAPE` for shapes drawn as plain boxes, and core's
  inline-feature warnings (`fa:fa-…` icons, `$$…$$` math) once each, in the order labels
  are read.

## Requirement diagrams

`crates/naiad-requirement` ports `@mermaid-js/diagram-requirement@13.0.0-alpha.3` (lexer,
recursive-descent parser, builder, layout, render, ascii). It replaced naiad's Mermaid 12 port.

- The lexer is the jison-v13 family's state machine (string, style, `accTitle`, `accDescr`
  states). A blank line ends with its own `NewlineAfterBlank` token (D431), and `direction`
  is a keyword only at the start of a line (D432). `text` and the other field names are
  keywords, so a value or name spelled like one must be quoted.
- The parser recovers per statement; a box's body keeps the first value of a repeated field.
  The builder warns `REQUIREMENT_STYLE_DROPPED`, `REQUIREMENT_DUPLICATE`,
  `REQUIREMENT_SHARED_NAME` and `REQUIREMENT_UNKNOWN_NODE` (one warning listing every relation
  to a name that is no box; those relations are left out).
- `style`, `class` and `classDef` copy styles onto boxes up to `MAX_STYLE_COPIES` (1,000,000,
  Pele's limit). Past it the layout throws core's `LimitError` (`maxLayoutWork`), which naiad
  reports as `LAYOUT_LIMIT`.
- Layout: the pipeline's graph engine (`layoutKind: 'graph'`) with room for the markers; text
  output lays out in cells with the cell profile.
- Lines use `flowchart.curve` (`rounded` when unset), as v12 did. The `requirement` section's
  own keys are `useMaxWidth` and v12's box keys (`rect_fill`, …, `line_height`), which nothing
  reads: the theme table (`requirementBackground`, `requirementBorderColor`,
  `requirementBorderSize`, `requirementTextColor`, `relationColor`, `relationLabelBackground`,
  `relationLabelColor`, `relationStrokeWidth`, `relationArrowScale`) draws the boxes.
  The generated defaults also hold `theme: redux-color`, which nothing reads.
- Text output warns `ASCII_DROPPED` for styles, curves, emphasis and accessibility. The curve
  warning fires whenever the resolved config has `flowchart.curve` and it is not a step curve.
  Upstream's config has no `flowchart.curve` unless one is set; naiad's `Options` holds
  `rounded` in its place, so naiad treats `rounded` as unset (a `curve: rounded` set
  explicitly does not warn in naiad, a known gap).
- Checked: the corpus and configured cases (SVG, text, warnings), 495 parse cases
  (`conformance/parse/requirement.json`) and 1,500 generated diagrams.

## dagre (Mermaid 12's layout)

`naiad_core::v12::dagre` ports dagre-d3-es 7.0.14, which naiad's v12 ports lay out with
(checked against dagre on 800 generated graphs, 400 of them with clusters, in
`conformance/experimental/dagre.json`, written by `tools/dagre.mjs`). naiad's own limits: at
most 50,000 nodes with the dummies of long edges, and work budgets for network simplex
(1,000,000 node and edge visits) and the ordering sweeps (5,000,000). dagre's
`buildLayerGraph` scans every node for each rank; naiad groups the nodes by rank once, in the
same order.

### dagre with clusters

`naiad_core::v12::dagre` lays out compound graphs (`NodeInput::parent`) as dagre-d3-es does:
the nesting graph (`nestingGraph.run` and `cleanup`, `removeEmptyRanks`), `parentDummyChains`,
`addBorderSegments`, the ordering with layer graphs that keep each cluster's nodes together
(`buildLayerGraph`, a recursive `sortSubgraph`, `resolveConflicts` with the constraint graph
`addSubgraphConstraints` builds), the type-2 conflicts and border sides of Brandes and Köpf,
and `removeBorderNodes`, which sizes each cluster to its border nodes.

- `buildLayoutGraph` walks the input graph's nodes in graphlib's order (array-index ids first)
  and sets each one's parent right after it, so a parent that comes later in the input is
  inserted early. That order decides the initial ordering, so the caller passes nodes in the
  order its graph inserted them.
- `resolveConflicts` iterates its entries as an object keyed by node id (array indices
  first). Merging two entries without weights gives a `NaN` barycenter, which `sort` still
  sorts (it has the property), so the comparator is not a total order there: naiad sorts as
  V8 does on short arrays (one run, then binary insertion).
- `findType2Conflicts` scans the rest of the layer inside its loop, once per node, with
  `nextNorthPos` possibly `undefined` (comparisons with it are false).
- An edge that ends at a cluster makes dagre fail (`Cannot set properties of undefined`), and
  a cluster inside itself makes graphlib throw; naiad returns `Error::Disconnected` and
  `Error::ParentCycle`. Clusters nest at most 100 deep (`MAX_DEPTH`, naiad's limit).
- On about 12,000 further generated graphs with up to 8 clusters and 30 nodes, naiad matched
  dagre on every node, cluster size, edge point and label.
- Self edges (`v == w`) leave the graph before `acyclic` and come back after `position`:
  `insertSelfEdges` puts a dummy as big as the edge's label right of the node in its layer
  (renumbering the layer), and `positionSelfEdges` routes the edge through five points from
  the node's right side around the dummy, with the label at the dummy. Mermaid 12's own
  wrapper splits self loops into helper nodes, but an edge it moves from a flow to a node
  inside it can become one.

## Language service and highlighting (13.0.0-alpha.3)

- v13 ships an editor stack: `@mermaid-js/language-service` (parse results with symbols,
  statements, tokens and a probe; completion, hover and semantic tokens built on each diagram's
  facets), `@mermaid-js/language-server` (LSP over it) and
  `@mermaid-js/language-service-monaco`. naiad's `naiad lsp` takes only the highlighting so far:
  navigation (definition, references) needs each diagram's symbol table, which the ports do not
  expose yet.
- The Monaco package carries a generated Monarch grammar per v13 diagram type
  (`dist/generated/<id>.monarch.js`, 32 of them in alpha.3, named by the diagram id; alpha.2 had
  22, alpha.3 adds agentflow, architecture, block, c4, eventmodeling, ishikawa, railroad,
  requirement, treeView and usecase; swimlane, drawn by flowchart, has none): `tokenPostfix`,
  `defaultToken: ""`, `includeLF: true`, `start: "frontMatterStart"`, `ignoreCase` on some, and
  rules `[regex, {token, next?, switchTo?}]` only (no cases, groups, brackets or embedded
  languages). Tokens: annotation, comment, keyword, string, delimiter, variable, constant,
  operator, number, function and `""`. The semantic token legend of the language service
  (`semantic-tokens.js`) maps categories as naiad maps the Monarch tokens: punctuation to
  `operator`, constants to `enumMember`, meta (front matter, directives) to `macro`.
- The sequence and state grammars use regex modifiers (`(?i:box)`), which Node 22 parses only
  with `--js-regexp-modifiers` (`monarch.mjs` sets it); fancy-regex reads them as written.
- alpha.3's requirement grammar starts its `direction` rules with a lookbehind of varying
  length, `(?<=(?:^|\n)[^\S\n]*)`, which fancy-regex cannot compile. Since Monaco matches on
  the rest of the line, such a leading lookbehind holds exactly when its pattern matches the
  empty text, and the highlighter replaces it by that (nothing, or `(?!)`).
- Monaco's Monarch lexer runs each rule as `^(?:…)` on the rest of the line (so lookbehinds
  see nothing before the position), a rule starting with `^` only at column 0, merges
  consecutive tokens of the same type, emits nothing for the line feed it appends, and throws
  on an empty match that changes no state, on popping the last state and past 100 states;
  `safeTokenize` then draws the line plain and keeps the state. Lines of 20,000 UTF-16 units
  or more are not tokenized.

## Icons extension (`@mermaid-js/plugin-icons`, 13.0.0-alpha.3)

- Icons are an extension: `registerExternalDiagrams([icons])` adds an inline provider for
  `(fa[bdklrs]?):fa-([\w-]+)` in labels and the context's `icon(name, size, options)` that
  flowchart (icon shapes), architecture (services, groups; bare names in the
  `mermaid-architecture` pack), mindmap (`::icon()`, see `mindmapIconName`) and treeView ask
  for glyphs. Packs come from `registerIconPacks([{ name, icons }])` (Iconify JSON; `prefix`
  becomes the registered name; a name registered again replaces its pack in place). naiad's
  `iconPacks` option is that list; pack loaders (`{ name, loader }`), pending placeholders and
  `ICON_PACKS_UNSUPPORTED` have no counterpart, since the packs are given whole.
- `ctx.icon` returns `undefined` with no extension (each diagram then warns its own
  `ICON_NOT_RENDERED` wording), `null` when the extension cannot draw the name (it warns
  itself, in `postRender`), or the glyph: the icon's Iconify box fitted into a `size` square,
  centred, its body converted into allow-listed nodes. A paint colour becomes the glyph's
  `color`; a gradient (`url(…)`) is painted onto its `currentColor` attributes instead.
- A label icon is an inline box of the font size (baseline 0.875 em) holding the glyph with its
  `currentColor` fills dropped; one still painting `currentColor` gets the class
  `mermaid-label-icon`, which `postRender` replaces by `color` = the nearest ancestor's `fill`
  (style first). Core lays boxes out as unbreakable pieces (`grownBaselines` grows a line to
  its tallest box) and writes them after the line's text, each in a `g` at its measured place.
- With any extension that has `postRender`, core checks the finished SVG against the
  allow-list again (`inertProblem`) and fails the render as `INTERNAL` on a problem. The
  writer's own output fails it only on numbers the allow-list refuses (`Infinity` in a
  `viewBox`, more than 15 digits), so naiad ports that part only: huge configs that render
  without the extension fail with it, as upstream.
- Mermaid in Node discovers every `@mermaid-js/plugin-*` package in `node_modules`, so with
  plugin-icons installed in `conformance/tools` every render would have the extension.
  `generate.mjs` turns discovery off (`initialize({ discovery: false })`) and registers the
  extension only on the instance for cases whose config has `iconPacks`.

## ZenUML diagrams (`@mermaid-js/diagram-zenuml`, 13.0.0-beta.1 in the beta.6 pin)

- naiad nests blocks at most 200 deep even when `limits.maxDepth` is lifted (default 100):
  parsing and layout recurse, and upstream's own stack overflow becomes a `LIMIT` error there.
- One plugin, id `zenuml`, detected by `zenuml` as a whole word (`/^\s*zenuml(?![\w-])/`); there
  is no `zenuml-beta` form. SVG only: upstream has no text output, so `naiad-zenuml` renders no
  ASCII, and cell (ASCII) units in the theme are dropped.
- The source is a ZenUML script: participants and calls (`A->B.method()`, `new`, assignments,
  `return` lines, `async` messages), nested call blocks, `if`/`else`, `opt`, `loop`, `par`,
  `critical`, `break`, `try`/`catch`/`finally`, `group`, `ref`, dividers, `accTitle`/`accDescr`
  and comments. Parse diagnostics and their byte ranges come from the upstream parser; the
  parser fixture `conformance/parse/zenuml.json` checks 189 sources against it.
- Upstream looks up keywords in a plain object, so inherited names (`constructor`, `__proto__`,
  `toString` and the like) are read as an end-of-input token rather than an identifier. The
  lexer keeps that list (`INHERITED` in `lexer.rs`) so these sources produce upstream's output.
- Annotators such as `@Actor` and `@Database` pick the participant shape. `annotatorKind`
  looks the lowercased name up in a plain object, so `@constructor` and `@__proto__` find an
  inherited property instead of a shape. The participant's kind is then not a shape, and the
  render throws (`SHAPE_DRAWERS[p.kind] is not a function`, `INTERNAL`). The parse succeeds.
  Only those two names are inherited in lowercase form. The last declaration that sets a kind
  decides: a later plain declaration keeps it, and a later declaration with a built-in
  annotator (or `@Starter`) replaces it. Within one declaration, `@starter` after `@constructor`
  leaves the kind alone, so the render still fails. naiad keeps a per-participant flag
  (`inherited_kind`) and returns `INTERNAL`.
- The theme `role` argument is dropped.
- Not ported: the AST, spans, symbols and probe exports of the upstream package (naiad renders
  SVG only), and the Monaco grammar, since `@mermaid-js/language-service-monaco` has no ZenUML
  grammar to mirror.
