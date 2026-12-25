//! WebAssembly bindings for naiad, published to npm as `@naiad-rs/web`.
//!
//! The JavaScript API mirrors the Rust facade: `render(source, options?)` returns an SVG
//! string and throws a `NaiadError`, `renderAscii(source, options?)` draws text, and
//! `detect(source)` returns the diagram type. Options
//! take the serde form of [`naiad::Options`] (camelCase keys, as in Mermaid's config) and
//! errors carry the serde form of [`naiad::Error`], so nothing is converted by hand.

use naiad::OffsetUnit;
use serde::Serialize;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(typescript_custom_section)]
const TS_TYPES: &'static str = r#"
/** Render options, in the camelCase form of Mermaid's config. */
export interface Options {
  /** The render id: the prefix of element ids inside the SVG. Default `"naiad"`. */
  id?: string;
  /**
   * Mermaid's root `fontSize` (default 16). Only timelines read it: their box heights scale
   * with it. Text sizes come from the theme.
   */
  fontSize?: number | null;
  /**
   * Mermaid's `theme`: `default` (default), `dark`, `redux-color`, `redux`, `redux-dark`,
   * `redux-dark-color`, `classic`, `classic-dark`, `forest`, `neutral`, `base`, `neo`, `neo-dark`, or `auto` (`dark`
   * under `prefers-color-scheme: dark`). An unknown name warns `THEME_UNAVAILABLE`.
   */
  theme?: string | null;
  /**
   * Mermaid's `themeVariables`: theme variables (`primaryColor`, `pie1`, `darkMode`,
   * palettes such as `cScale`, …) that override the theme's values. A value that is not
   * allowed warns `THEME_VARIABLE_DROPPED`.
   */
  themeVariables?: Record<string, unknown> | null;
  /** Mermaid's root `fontFamily`: sets `themeVariables.fontFamily` unless that is set. */
  fontFamily?: string | null;
  /**
   * Mermaid's `layout` for graph diagrams (flowcharts, class, state and ER diagrams,
   * mindmaps, …). naiad has `layered` (or `dagre`), `compass`, `swimlane`, `grid` (rows and
   * columns, see the `grid` section), its own `pinned` (flowcharts, swimlanes and agentflows,
   * nodes at their `@{ x, y }`, lines by their edge's `@{ from, to, via }`) and the `tree` mindmaps use by default (or
   * `cose-bilkent`, `tidy-tree`); other names lay out with the diagram's default and warn
   * `ELK_NOT_INSTALLED` (`elk`, `elk.*`) or `LAYOUT_UNKNOWN`.
   */
  layout?: string | null;
  /** Mermaid's root `wrap`: `true` wraps sequence diagram labels. */
  wrap?: boolean | null;
  /**
   * Mermaid's root `lineHops` (default `false`): where two edge lines of a flowchart, class,
   * state or ER diagram or mindmap cross on straight runs, one hops over the other with a small
   * arc (`true`, `"arc"`) or a break (`"gap"`). Text output ignores it.
   */
  lineHops?: boolean | "arc" | "gap" | null;
  /**
   * Mermaid's `securityLevel`, an integrator key: `"strict"`, the default (links may use
   * `http`, `https`, `mailto` or the `linkSchemes`), or `"stricter"` (relative links and images
   * only). `"loose"` acts as `"strict"`; Mermaid 12's `antiscript` and `sandbox`, the retired
   * `"default"`, and any other value, act as `"strict"` and warn `SECURITY_LEVEL`. Refused URLs warn `URL_REFUSED`. Diagram text cannot set it.
   */
  securityLevel?: "strict" | "stricter" | "loose" | "default" | "antiscript" | "sandbox" | null;
  /**
   * The lowercase URL schemes links may use besides relative ones, in place of `http`,
   * `https` and `mailto` (images never take them). Diagram text cannot set it.
   */
  linkSchemes?: string[] | null;
  /**
   * Mermaid's `output`, an integrator key: `cssVariables: false` writes theme colours,
   * lengths, fonts and filters as values instead of `var(--_alias)`, without alias
   * declarations on the root or the `auto` style sheet. Diagram text cannot set it.
   */
  output?: { cssVariables?: boolean | null } | null;
  /**
   * Icon packs for Mermaid's icons extension (`@mermaid-js/plugin-icons`), an integrator key:
   * `{ name, icons }`, `icons` a pack's Iconify JSON. Given (even empty), the extension is on:
   * `fa:fa-car` in labels and icon shapes (flowchart, architecture, mindmap, treeView) draw the
   * pack's glyphs, as `registerIconPacks` does in Mermaid. A later pack replaces an earlier one
   * of the same name. Diagram text cannot set it.
   */
  iconPacks?: { name: string; icons: Record<string, unknown> }[] | null;
  /**
   * Mermaid 12's root `maxTextSize`, an integrator key: sets `limits.maxSourceLength` unless
   * `limits` sets it. `Infinity` or `null` for no limit.
   */
  maxTextSize?: number | null;
  /** Mermaid 12's root `maxEdges`: sets `limits.maxEdges` unless `limits` sets it. */
  maxEdges?: number | null;
  /**
   * The integrator's resource limits; each wins over `maxTextSize` and `maxEdges`. Values are
   * non-negative numbers, `Infinity` (or `null`) for no limit; anything else is
   * `invalid_options`. A breach is a `parse` error with the limit's diagnostic. Diagram text
   * cannot set them.
   */
  limits?: {
    /** The longest diagram text in UTF-16 code units (50,000), `SOURCE_LIMIT`. */
    maxSourceLength?: number | null;
    /** The most edges (5,000), `EDGE_LIMIT`. */
    maxEdges?: number | null;
    /** The most nodes (10,000), `NODE_LIMIT`. */
    maxNodes?: number | null;
    /** The deepest nesting (100), `DEPTH_LIMIT`. */
    maxDepth?: number | null;
    /** The longest SVG or text output in UTF-16 code units (4,000,000), `OUTPUT_LIMIT`. */
    maxOutputLength?: number | null;
    /** The most layout steps where a layout counts them (1,500,000), `LAYOUT_LIMIT`. */
    maxLayoutWork?: number | null;
  } | null;
  /** The `ascii` config section, read by `renderAscii`. */
  ascii?: {
    /** `unicode` box drawing (default) or pure `ascii`. */
    charset?: "unicode" | "ascii" | null;
    /** `compact` (default) or `roomy`: more room in and between boxes. */
    padding?: "compact" | "roomy" | null;
    /**
     * Columns the drawing should fit: the layout tightens and may turn LR drawings top-down.
     * Never cropped; a wider drawing warns `ASCII_TOO_WIDE`.
     */
    maxWidth?: number | null;
  } | null;
  /** The `pie` config section. */
  pie?: {
    textPosition?: number;
    useMaxWidth?: boolean;
    donutHole?: number;
    legendPosition?: "left" | "right" | "top" | "bottom" | "center";
    highlightSlice?: string;
  } | null;
  /** The `flowchart` config section. Numbers outside 0–10000 fall back to the defaults. */
  flowchart?: {
    useMaxWidth?: boolean | null;
    diagramPadding?: number | null;
    nodeSpacing?: number | null;
    rankSpacing?: number | null;
    /** `rounded`, `linear`, `basis`, `step`, … */
    curve?: string | null;
    padding?: number | null;
    wrappingWidth?: number | null;
    minNodeWidth?: number | null;
    inheritDir?: boolean | null;
    /** In Mermaid's schema; accepted and unused. */
    titleTopMargin?: unknown;
    /** In Mermaid's schema; accepted and unused. */
    stepNumbers?: unknown;
    /** In Mermaid's schema; accepted and unused. */
    stepDuration?: unknown;
    /** Read only by agentflow diagrams: the space above and below a flow's title. */
    subGraphTitleMargin?: { top?: number | null; bottom?: number | null } | null;
  } | null;
  /** The `sequence` config section. Numbers may be strings, as in Mermaid's config. */
  sequence?: {
    useMaxWidth?: boolean | null;
    mirrorActors?: boolean | null;
    rightAngles?: boolean | null;
    showSequenceNumbers?: boolean | null;
    hideUnusedParticipants?: boolean | null;
    wrap?: boolean | null;
    messageAlign?: "left" | "center" | "right" | null;
    noteAlign?: "left" | "center" | "right" | null;
    actorMargin?: number | string | null;
    width?: number | string | null;
    height?: number | string | null;
    activationWidth?: number | string | null;
    wrapPadding?: number | string | null;
    labelBoxWidth?: number | string | null;
    labelBoxHeight?: number | string | null;
    diagramMarginX?: number | string | null;
    diagramMarginY?: number | string | null;
    bottomMarginAdj?: number | string | null;
    boxMargin?: number | string | null;
    boxTextMargin?: number | string | null;
    noteMargin?: number | string | null;
    actorFontFamily?: string | null;
    actorFontSize?: number | string | null;
    actorFontWeight?: number | string | null;
    messageFontFamily?: string | null;
    messageFontSize?: number | string | null;
    messageFontWeight?: number | string | null;
    noteFontFamily?: string | null;
    noteFontSize?: number | string | null;
    noteFontWeight?: number | string | null;
  } | null;
  /** The `class` config section. Class edges are drawn with `flowchart.curve` (in builds with flowcharts). */
  class?: {
    useMaxWidth?: boolean | null;
    /** Room around class box parts, notes and namespaces, px. */
    padding?: number | string | null;
    nodeSpacing?: number | string | null;
    rankSpacing?: number | string | null;
    diagramPadding?: number | string | null;
    hideEmptyMembersBox?: boolean | null;
    hierarchicalNamespaces?: boolean | null;
  } | null;
  /** The `state` config section. Numbers may be strings, as in Mermaid's config. */
  state?: {
    useMaxWidth?: boolean | null;
    /** The width labels wrap at, px. */
    wrappingWidth?: number | string | null;
    /** The narrowest a state box is drawn, px. */
    minNodeWidth?: number | string | null;
    nodeSpacing?: number | string | null;
    rankSpacing?: number | string | null;
    /** Accepted and unused by state diagrams. */
    titleTopMargin?: number | string | null;
  } | null;
  /** The `er` config section. Numbers may be strings, as in Mermaid's config. */
  er?: {
    useMaxWidth?: boolean | null;
    /** The margin around the drawing, px. */
    diagramPadding?: number | string | null;
    /** The narrowest an entity without attributes is drawn, px. */
    minEntityWidth?: number | string | null;
    /** Room around the text of every table cell, px. */
    entityPadding?: number | string | null;
    nodeSpacing?: number | string | null;
    rankSpacing?: number | string | null;
  } | null;
  /**
   * The `journey` config section. Lengths are numbers from 0 to 10000 px; others fall back to
   * the default with a `JOURNEY_CONFIG` warning.
   */
  journey?: {
    useMaxWidth?: boolean | null;
    /** The margins left and right, and above and below the drawing, px. */
    diagramMarginX?: number | null;
    diagramMarginY?: number | null;
    /** Where the tasks start when the legend fits left of it, px. */
    leftMargin?: number | null;
    /** Where actor names in the legend wrap, px. */
    maxLabelWidth?: number | null;
    /** A task's width and height, px. */
    width?: number | null;
    height?: number | null;
    /** The gap between tasks, px. */
    taskMargin?: number | null;
    boxTextMargin?: number | null;
    taskFontFamily?: string | null;
    /** A CSS font size, or a number in px. */
    taskFontSize?: number | string | null;
    titleFontFamily?: string | null;
    /** A CSS font size, or a number in px (default `4ex`). */
    titleFontSize?: number | string | null;
    titleColor?: string | null;
    /** Colours of section and task names, by section. */
    sectionColours?: string[] | null;
    /** Colours of the actors' dots. */
    actorColours?: string[] | null;
  } | null;
  /**
   * The `timeline` config section. Lengths are numbers of at least 0; others fall back to the
   * default with a `TIMELINE_CONFIG_IGNORED` warning.
   */
  timeline?: {
    useMaxWidth?: boolean | null;
    /** Where the axis starts, left of the boxes, px (default 150). */
    leftMargin?: number | null;
    /** The margin around the drawing, px (default 50). */
    padding?: number | null;
    /** Draw every period in the first colour when there are no sections. */
    disableMulticolor?: boolean | null;
  } | null;
  /**
   * The `quadrantChart` config section. Lengths are numbers of at least 0 (or strings that
   * read as one); others fall back to the default with a `QUADRANT_CONFIG_INVALID` warning.
   */
  quadrantChart?: {
    useMaxWidth?: boolean | null;
    /** The chart's size, px (default 500 by 500). */
    chartWidth?: number | string | null;
    chartHeight?: number | string | null;
    titleFontSize?: number | string | null;
    titlePadding?: number | string | null;
    quadrantPadding?: number | string | null;
    xAxisLabelPadding?: number | string | null;
    yAxisLabelPadding?: number | string | null;
    xAxisLabelFontSize?: number | string | null;
    yAxisLabelFontSize?: number | string | null;
    quadrantLabelFontSize?: number | string | null;
    quadrantTextTopPadding?: number | string | null;
    pointTextPadding?: number | string | null;
    pointLabelFontSize?: number | string | null;
    pointRadius?: number | string | null;
    /** Where the x axis goes when there are no points (with points it is at the bottom). */
    xAxisPosition?: "top" | "bottom" | null;
    yAxisPosition?: "left" | "right" | null;
    quadrantInternalBorderStrokeWidth?: number | string | null;
    quadrantExternalBorderStrokeWidth?: number | string | null;
  } | null;
  /**
   * The `gantt` config section. Charts are scheduled at 2000-01-01T00:00:00Z, in UTC. A
   * length that is not a number of at least 0 (`numberSectionStyles`: 1), or a font size
   * that is neither a number nor a CSS size, falls back to the default with a
   * `GANTT_CONFIG_IGNORED` warning. `theme` (Mermaid 12's per-diagram theme), when a string,
   * beats the root `theme`.
   */
  gantt?: {
    useMaxWidth?: boolean | null;
    theme?: string | null;
    /** The chart's width, px (default 1200). */
    useWidth?: number | null;
    titleTopMargin?: number | null;
    barHeight?: number | null;
    barGap?: number | null;
    topPadding?: number | null;
    rightPadding?: number | null;
    leftPadding?: number | null;
    gridLineStartPadding?: number | null;
    fontSize?: number | string | null;
    sectionFontSize?: number | string | null;
    numberSectionStyles?: number | null;
    /** A d3 time format for the axis labels (default `%Y-%m-%d`). */
    axisFormat?: string | null;
    /** `1day`, `2week`, … */
    tickInterval?: string | null;
    topAxis?: boolean | null;
    /** `compact` packs tasks into fewer rows. */
    displayMode?: string | null;
    weekday?: string | null;
  } | null;
  /**
   * The `gitGraph` config section. `titleTopMargin` (25) and `diagramPadding` (8) must be
   * numbers of at least 0, else the default with a `GIT_CONFIG_IGNORED` warning; a name or
   * order of another type, and a flag that is not a boolean, keep the default.
   */
  gitGraph?: {
    /** Scale the SVG to its container (true); only `false` turns it off. */
    useMaxWidth?: boolean | null;
    titleTopMargin?: number | null;
    diagramPadding?: number | null;
    /** The first branch's name (default `main`). */
    mainBranchName?: string | null;
    /** The first branch's `order:` (0). */
    mainBranchOrder?: number | null;
    showCommitLabel?: boolean | null;
    showBranches?: boolean | null;
    rotateCommitLabel?: boolean | null;
    /** Place each commit one step after its closest parent (false). */
    parallelCommits?: boolean | null;
  } | null;
  /**
   * The `xyChart` config section. Numbers may also be numeric strings; a value of the wrong
   * type falls back to the default with an `XYCHART_CONFIG_INVALID` warning.
   */
  xyChart?: {
    useMaxWidth?: boolean | null;
    width?: number | null;
    height?: number | null;
    titleFontSize?: number | null;
    titlePadding?: number | null;
    showDataLabel?: boolean | null;
    showDataLabelOutsideBar?: boolean | null;
    showTitle?: boolean | null;
    showLegend?: boolean | null;
    legendFontSize?: number | null;
    legendPadding?: number | null;
    /** `"vertical"` (the default) or `"horizontal"`; the chart's own header wins. */
    chartOrientation?: "vertical" | "horizontal" | null;
    plotReservedSpacePercent?: number | null;
    xAxis?: XyChartAxis | null;
    yAxis?: XyChartAxis | null;
  } | null;
  /**
   * The `packet` config section. Lengths may be numbers or numeric strings; one that is not
   * a finite number at least its minimum (a whole number for `bitsPerRow`) falls back to the
   * default with a `PACKET_CONFIG_INVALID` warning.
   */
  packet?: {
    useMaxWidth?: boolean | null;
    rowHeight?: number | string | null;
    bitWidth?: number | string | null;
    bitsPerRow?: number | string | null;
    showBits?: boolean | null;
    /** `"ascending"` (the default) or `"descending"`. */
    bitOrder?: "ascending" | "descending" | null;
    paddingX?: number | string | null;
    paddingY?: number | string | null;
  } | null;
  /**
   * The `radar` config section, with its defaults: `useMaxWidth` (true), `width` (600),
   * `height` (600), `marginTop`, `marginRight`, `marginBottom` and `marginLeft` (50 each),
   * `axisScaleFactor` (1), `axisLabelFactor` (1.05) and `curveTension` (0.17, from 0 to 1).
   * Numbers may be written as strings. A value out of range or not a number falls back to
   * the default with a `RADAR_CONFIG_INVALID` warning.
   */
  radar?: {
    useMaxWidth?: boolean | null;
    width?: number | string | null;
    height?: number | string | null;
    marginTop?: number | string | null;
    marginRight?: number | string | null;
    marginBottom?: number | string | null;
    marginLeft?: number | string | null;
    axisScaleFactor?: number | string | null;
    axisLabelFactor?: number | string | null;
    curveTension?: number | string | null;
  } | null;
  /**
   * The `treemap` config section. `valueFormat` is a d3-format specifier (`","` by default,
   * with Mermaid 12's `$` forms). A length that is not a number of 0 or more, or a
   * `valueFormat` that is not a string, falls back to the default with a
   * `TREEMAP_CONFIG_INVALID` warning; `borderWidth`, `valueFontSize` and `labelFontSize` are
   * read but unused, as in Mermaid.
   */
  treemap?: {
    useMaxWidth?: boolean | null;
    padding?: number | string | null;
    diagramPadding?: number | string | null;
    showValues?: boolean | null;
    nodeWidth?: number | string | null;
    nodeHeight?: number | string | null;
    borderWidth?: number | null;
    valueFontSize?: number | null;
    labelFontSize?: number | null;
    valueFormat?: string | null;
  } | null;
  /**
   * The `sankey` config section. `linkColor` is `"gradient"`, `"source"`, `"target"` or a
   * colour, `nodeColors` maps node names to colours. Lengths may be numbers or numeric
   * strings; a value that does not read falls back to the default with a
   * `SANKEY_CONFIG_INVALID` warning, and a colour that fails the colour check with
   * `SANKEY_COLOR_INVALID`.
   */
  sankey?: {
    useMaxWidth?: boolean | null;
    width?: number | string | null;
    height?: number | string | null;
    linkColor?: string | null;
    nodeAlignment?: "left" | "right" | "center" | "justify" | null;
    showValues?: boolean | null;
    prefix?: string | null;
    suffix?: string | null;
    nodeWidth?: number | string | null;
    nodePadding?: number | string | null;
    labelStyle?: "legacy" | "outlined" | null;
    nodeColors?: Record<string, string> | null;
  } | null;
  /**
   * The `c4` config section, with its defaults: `useMaxWidth` (true), `diagramMarginX` (50),
   * `diagramMarginY` (10), `c4ShapeMargin` (50), `c4ShapePadding` (20), `width` (216, an
   * element's width), `nextLinePaddingX` (0), `c4ShapeInRow` (4), `c4BoundaryInRow` (2) and
   * `wrap` (true; relation and boundary texts wrap only when the root `wrap` is on too).
   * Lengths are numbers or numeric strings of 0 or more, row counts whole numbers of 1 or
   * more; another value is the default. Each element type (`person`, `external_system_db`, …)
   * and `boundary` and `message` take `<type>FontFamily`, `<type>FontSize` and
   * `<type>FontWeight`, and each element type `<type>_bg_color` and `<type>_border_color`. A
   * colour that is not one draws the default and warns `C4_COLOR_INVALID`; a font family
   * Mermaid refuses warns `STYLE_VALUE_DROPPED`. `height`, `boxMargin`, `wrapPadding` and
   * `useWidth` are accepted and unused.
   */
  c4?: {
    useMaxWidth?: boolean | null;
    diagramMarginX?: number | string | null;
    diagramMarginY?: number | string | null;
    c4ShapeMargin?: number | string | null;
    c4ShapePadding?: number | string | null;
    width?: number | string | null;
    height?: number | string | null;
    boxMargin?: number | string | null;
    c4ShapeInRow?: number | string | null;
    c4BoundaryInRow?: number | string | null;
    nextLinePaddingX?: number | string | null;
    wrap?: boolean | null;
    wrapPadding?: number | string | null;
    boundaryFontSize?: number | string | null;
    boundaryFontFamily?: string | null;
    boundaryFontWeight?: string | number | null;
    messageFontSize?: number | string | null;
    messageFontFamily?: string | null;
    messageFontWeight?: string | number | null;
    [key: string]: unknown;
  } | null;
  /**
   * The `requirement` config section: `useMaxWidth`. Mermaid 12's box keys (`rect_fill`,
   * `text_color`, `rect_border_size`, `rect_border_color`, `rect_min_width`,
   * `rect_min_height`, `fontSize`, `rect_padding`, `line_height`) are accepted and unused: the
   * theme draws the boxes. Lines are drawn with `flowchart.curve`.
   */
  requirement?: {
    useMaxWidth?: boolean | null;
    [key: string]: unknown;
  } | null;
  /**
   * The `architecture` config section: `iconSize` (80, a service's icon and a junction's
   * box) and `padding` (40, inside groups and round the drawing), numbers or numeric strings
   * from 0 to 10,000; another value draws with the default and warns
   * `ARCHITECTURE_CONFIG_IGNORED`. The root `layout` picks the engine (`compass` by default,
   * `layered`/`dagre` the layered one). `fontSize` and Mermaid 12's fcose keys are accepted
   * and unused.
   */
  architecture?: {
    useMaxWidth?: boolean | null;
    padding?: number | string | null;
    iconSize?: number | string | null;
    fontSize?: number | null;
    randomize?: boolean | null;
    nodeSeparation?: number | null;
    idealEdgeLengthMultiplier?: number | null;
    edgeElasticity?: number | null;
    numIter?: number | null;
    seed?: number | null;
  } | null;
  /**
   * The `block` config section, with its defaults: `useMaxWidth` (true) and `padding` (8, the
   * space between blocks, from 0 to 1,000). A padding that is not a finite number of 0 or more
   * is the default, and one over 1,000 is 1,000, with a `BLOCK_CONFIG_INVALID` warning.
   */
  block?: {
    useMaxWidth?: boolean | null;
    padding?: number | null;
  } | null;
  /**
   * The `kanban` config section, with its defaults: `useMaxWidth` (true), `padding` (8, from
   * 0 to 10,000), `sectionWidth` (200, a column's width up to 10,000; 0 is the default) and
   * `ticketBaseUrl` (its first `#TICKET#` is replaced by the card's ticket, and the card's
   * ticket links there). Numbers may be written as strings. A length that is not a number or
   * is out of range falls back to the default, and a `sectionWidth` under 26 is raised to 26,
   * each with a `KANBAN_CONFIG_IGNORED` warning.
   */
  kanban?: {
    useMaxWidth?: boolean | null;
    padding?: number | string | null;
    sectionWidth?: number | string | null;
    ticketBaseUrl?: string | null;
  } | null;
  /**
   * The `mindmap` config section, with its defaults: `useMaxWidth` (true), `padding` (10, a
   * number of 0 or more), `maxNodeWidth` (200, where labels wrap; above 0) and `colorBy`
   * (`"branch"`, or `"depth"`). Numbers may be written as strings. A length out of range or
   * not a number falls back to the default with a `MINDMAP_CONFIG_IGNORED` warning.
   * `layoutAlgorithm` is Mermaid 12's and unused: the root `layout` picks the engine (the
   * tree by default, `layered` on request).
   */
  mindmap?: {
    useMaxWidth?: boolean | null;
    padding?: number | string | null;
    maxNodeWidth?: number | string | null;
    colorBy?: "branch" | "depth" | null;
    layoutAlgorithm?: string | null;
  } | null;
  /**
   * The `cynefin` config section, with its defaults: `useMaxWidth` (true), `width` (800),
   * `height` (600), `padding` (40), `showDomainDescriptions` (true), `boundaryAmplitude` (8,
   * clamped to 0 to 50) and `seed` (0: the boundaries are seeded from the SVG's id). A value
   * that is not a number of the right range falls back to the default with a
   * `CYNEFIN_CONFIG_INVALID` warning; `showDomainDescriptions` is read for truth.
   */
  cynefin?: {
    useMaxWidth?: boolean | null;
    width?: number | null;
    height?: number | null;
    padding?: number | null;
    showDomainDescriptions?: boolean | null;
    boundaryAmplitude?: number | null;
    seed?: number | null;
  } | null;
  /**
   * The `ishikawa` config section, with its defaults: `useMaxWidth` (true) and
   * `diagramPadding` (20, at least 0; a number or a numeric string). A value that cannot be
   * used falls back to the default, as in Mermaid.
   */
  ishikawa?: {
    useMaxWidth?: boolean | null;
    diagramPadding?: number | string | null;
  } | null;
  /**
   * The `venn` config section: `useMaxWidth` (true), `width` (800), `height` (450),
   * `padding` (15, around the circles) and `useDebugLayout` (false). A length may be a
   * numeric string; a value of the wrong type or below its minimum (1, or 0 for `padding`)
   * is the default, without a warning. `theme` (Mermaid 12's per-diagram theme), when a
   * string, beats the root `theme`.
   */
  venn?: {
    useMaxWidth?: boolean | null;
    width?: number | string | null;
    height?: number | string | null;
    padding?: number | string | null;
    useDebugLayout?: boolean | null;
    theme?: string | null;
  } | null;
  /**
   * The `wardley-beta` config section. Its keys and defaults: `useMaxWidth` (true),
   * `width` (900), `height` (600; a `size [w, h]` in the source wins), `padding` (48),
   * `nodeRadius` (6), `nodeLabelOffset` (8), `axisFontSize` (12), `labelFontSize` (10),
   * `showGrid` (false) and `theme` (beats the root `theme`). A length that is not a number
   * in range falls back to the default with a `WARDLEY_CONFIG_INVALID` warning.
   */
  "wardley-beta"?: {
    useMaxWidth?: boolean | null;
    width?: number | null;
    height?: number | null;
    padding?: number | null;
    nodeRadius?: number | null;
    nodeLabelOffset?: number | null;
    axisFontSize?: number | null;
    labelFontSize?: number | null;
    showGrid?: boolean | null;
    theme?: string | null;
  } | null;
  /**
   * The `railroad` config section, read by every railroad notation (`railroad-beta`,
   * `railroad-ebnf-beta`, `railroad-abnf-beta`, `railroad-peg-beta`). Keys and defaults:
   * `useMaxWidth` (true), `padding` (10), `verticalSeparation` (8), `horizontalSeparation`
   * (10), `arcRadius` (10), `strokeWidth` (2), `markerRadius` (5), `fontSize` and
   * `fontFamily` (the theme's), and the colours `terminalFill`, `terminalStroke`,
   * `terminalTextColor`, `nonTerminalFill`, `nonTerminalStroke`, `nonTerminalTextColor`,
   * `lineColor`, `markerFill`, `specialFill`, `specialStroke` and `ruleNameColor` (the
   * theme's `railroad*` variables). Lengths may be strings (`"12px"`); a length that is not
   * a number from 0 up to 10000, a colour or a font family is drawn with the default (or the
   * theme's) with a `RAILROAD_CONFIG_INVALID` warning. `compactMode`, `showMarkers`,
   * `commentFill`, `commentStroke` and `commentTextColor` are accepted and unused.
   */
  railroad?: {
    useMaxWidth?: boolean | null;
    compactMode?: boolean | null;
    padding?: number | string | null;
    verticalSeparation?: number | string | null;
    horizontalSeparation?: number | string | null;
    arcRadius?: number | string | null;
    fontSize?: number | string | null;
    fontFamily?: string | null;
    terminalFill?: string | null;
    terminalStroke?: string | null;
    terminalTextColor?: string | null;
    nonTerminalFill?: string | null;
    nonTerminalStroke?: string | null;
    nonTerminalTextColor?: string | null;
    lineColor?: string | null;
    strokeWidth?: number | string | null;
    markerFill?: string | null;
    commentFill?: string | null;
    commentStroke?: string | null;
    commentTextColor?: string | null;
    specialFill?: string | null;
    specialStroke?: string | null;
    ruleNameColor?: string | null;
    showMarkers?: boolean | null;
    markerRadius?: number | string | null;
  } | null;
  /**
   * The `usecase` config section, with upstream's defaults: `useMaxWidth` (true),
   * `wrappingWidth` (120), `minNodeWidth` (120), `nodeSpacing` (50), `rankSpacing` (50),
   * `diagramPadding` (20), `actorFontSize` (14), `usecaseFontSize` (12), `actorFontFamily`
   * and `usecaseFontFamily` (the theme's font), `actorFontWeight` and `usecaseFontWeight`
   * (`normal`), and `colorScheme` (`"role"`, or `"rotate"` to colour nodes through the
   * theme's palette). A value the layout cannot use falls back to the default with a
   * `USECASE_CONFIG_IGNORED` warning. `theme` and `layout` beat the root ones; `look` and
   * `useWidth` are accepted and unused.
   */
  usecase?: {
    useMaxWidth?: boolean | null;
    wrappingWidth?: number | string | null;
    minNodeWidth?: number | string | null;
    nodeSpacing?: number | string | null;
    rankSpacing?: number | string | null;
    diagramPadding?: number | string | null;
    actorFontSize?: number | string | null;
    actorFontFamily?: string | null;
    actorFontWeight?: string | number | null;
    usecaseFontSize?: number | string | null;
    usecaseFontFamily?: string | null;
    usecaseFontWeight?: string | number | null;
    colorScheme?: string | null;
    theme?: string | null;
    look?: unknown;
    layout?: string | null;
    useWidth?: unknown;
  } | null;
  /**
   * The `swimlane` config section, read by core's `swimlane` layout (the default of
   * `swimlane-beta` diagrams, which are flowcharts, and any graph diagram's `layout:
   * "swimlane"`): `lineHops` (`"arc"`, the default, `"gap"`, or `false` for none; it beats
   * the root `lineHops`), and `ignoreCrossLaneEdges` (true), `optimizeRanksByCrossings`
   * (true) and `automaticLaneOrdering` (false), read for their truthiness. For a
   * `swimlane-beta` diagram, `theme`, `layout`, `look`, `useMaxWidth` and `useWidth` beat
   * the `flowchart` section's, which it reads too.
   */
  swimlane?: {
    lineHops?: "arc" | "gap" | false | null;
    ignoreCrossLaneEdges?: boolean | null;
    optimizeRanksByCrossings?: boolean | null;
    automaticLaneOrdering?: boolean | null;
    useMaxWidth?: unknown;
    theme?: unknown;
    look?: unknown;
    layout?: unknown;
    useWidth?: unknown;
  } | null;
  /**
   * The `grid` config section of `layout: "grid"`, as `@mermaid-js/layout-grid` reads it:
   * `placements` maps node and group ids to their cells (rows and columns count from 1),
   * `columns` is where nodes without a cell wrap (0, the default, picks), and the gaps and
   * paddings are lengths. `lineHops` (`"arc"` by default) beats the root one.
   */
  grid?: {
    placements?: Record<
      string,
      {
        row?: number;
        column?: number;
        horizontalAlign?: "left" | "center" | "right";
        verticalAlign?: "top" | "center" | "bottom";
      }
    > | null;
    columns?: number | null;
    rowGap?: number | null;
    columnGap?: number | null;
    cellGap?: number | null;
    containerPadding?: number | null;
    titleGap?: number | null;
    horizontalAlign?: "left" | "center" | "right" | null;
    verticalAlign?: "top" | "center" | "bottom" | null;
    curve?: string | null;
    edgeCornerRadius?: number | null;
    lineHops?: "arc" | "gap" | boolean | null;
  } | null;
  /**
   * The `agentflow` config section: `nodeSpacing` (50), `rankSpacing` (50), `wrappingWidth`
   * (120), `minNodeWidth` (120), `diagramPadding` (8), `titleTopMargin` (25) and `useMaxWidth`
   * (true). A length is a number from 0 below 10000 or a string that reads as one; anything
   * else is the default with an `AGENTFLOW_CONFIG_INVALID` warning. Agentflow diagrams also
   * read `padding`, `curve`, `inheritDir` and `subGraphTitleMargin` from the `flowchart`
   * section. `theme` and `layout` beat the root ones; `look` and `useWidth` are accepted and
   * unused.
   */
  agentflow?: {
    nodeSpacing?: number | string | null;
    rankSpacing?: number | string | null;
    wrappingWidth?: number | string | null;
    minNodeWidth?: number | string | null;
    diagramPadding?: number | string | null;
    titleTopMargin?: number | string | null;
    useMaxWidth?: boolean | null;
    theme?: unknown;
    look?: unknown;
    layout?: unknown;
    useWidth?: unknown;
  } | null;
  /**
   * The `eventmodeling` config section: `useMaxWidth` (true) and `padding` (30, a number of
   * 0 or more, or a string that reads as one; anything else is the default with an
   * `EVENTMODELING_CONFIG_INVALID` warning), and `rowHeight` (32, read by nothing).
   * `theme`, `look`, `layout` and `useWidth` are accepted and unused.
   */
  eventmodeling?: {
    useMaxWidth?: boolean | null;
    padding?: number | string | null;
    rowHeight?: number | null;
    theme?: unknown;
    look?: unknown;
    layout?: unknown;
    useWidth?: unknown;
  } | null;
  /**
   * The `json` config section, read by JSON diagrams: `maxValueWidth` (300, the width past
   * which a value wraps), `collapseDepth` (none: boxes deeper than it start folded) and
   * `useMaxWidth` (true). Numbers may be numeric strings, read as JavaScript reads them.
   */
  json?: {
    maxValueWidth?: number | string | null;
    collapseDepth?: number | string | null;
    useMaxWidth?: boolean | null;
  } | null;
  /**
   * The `zenuml` config section, read by ZenUML diagrams: `actorMargin` (50), `mirrorActors`
   * and `showSequenceNumbers` (false), `useMaxWidth` (true) and `markdownAlwaysOn`.
   */
  zenuml?: {
    actorMargin?: number | string | null;
    mirrorActors?: boolean | string | null;
    showSequenceNumbers?: boolean | string | null;
    useMaxWidth?: boolean | string | null;
    markdownAlwaysOn?: boolean | string | null;
  } | null;
  /**
   * The `treeView` config section: `rowIndent` (10), `paddingX` (5), `paddingY` (5) and
   * `lineThickness` (1), numbers of 0 or more (or strings that read as one); `showIcons`
   * (false) draws a folder or file icon before every name, `filenameIcons` and
   * `extensionIcons` map file names and extensions (`".rs"` or `"rs"`) to icon names, and
   * `defaultIconPack` is the pack of icon names without one. naiad draws only the built-in
   * `folder` and `file` icons and warns `ICON_NOT_RENDERED` for others. A value that does
   * not read is replaced by its default with a `TREEVIEW_CONFIG_INVALID` warning. `theme`,
   * `look`, `layout` and `useWidth` are accepted and unused.
   */
  treeView?: {
    useMaxWidth?: boolean | null;
    rowIndent?: number | string | null;
    paddingX?: number | string | null;
    paddingY?: number | string | null;
    lineThickness?: number | string | null;
    showIcons?: boolean | null;
    defaultIconPack?: string | null;
    filenameIcons?: Record<string, string> | null;
    extensionIcons?: Record<string, string> | null;
    theme?: unknown;
    look?: unknown;
    layout?: unknown;
    useWidth?: unknown;
  } | null;
  /** Other keys are accepted; `renderWithWarnings` reports them as `OPTION_UNKNOWN`. */
  [section: string]: unknown;
}

/** An axis of the `xyChart` config section. */
export interface XyChartAxis {
  showLabel?: boolean | null;
  labelFontSize?: number | null;
  labelPadding?: number | null;
  showTitle?: boolean | null;
  titleFontSize?: number | null;
  titlePadding?: number | null;
  showTick?: boolean | null;
  tickLength?: number | null;
  tickWidth?: number | null;
  showAxisLine?: boolean | null;
  axisLineWidth?: number | null;
  /** The bottom axis labels' rotation in degrees. */
  labelRotation?: number | null;
}

/**
 * A half-open range `[start, end)` of UTF-16 code unit offsets into the source, so
 * `source.slice(start, end)` is the text it points at.
 */
export interface Range {
  start: number;
  end: number;
}

/** One problem found in a diagram source. */
export interface Diagnostic {
  /** Upstream's stable code, such as `"UNEXPECTED"` or `"PIE_NEGATIVE_VALUE"`. */
  code: string;
  message: string;
  severity: "error" | "warning";
  range: Range;
}

/**
 * The error `render` throws: an `Error` whose `name` is `"NaiadError"`.
 * `kind` is `"parse"` (see `diagnostics`), `"unknown_diagram"`, `"unsupported_diagram"`
 * (see `diagram`), `"unsupported_format"` (`renderAscii` on a type without a text form; see
 * `diagram` and `format`), `"invalid_options"` or `"internal"` (the diagram cannot be drawn
 * for a reason outside the source, such as options that move a coordinate to infinity).
 */
export interface NaiadError extends Error {
  name: "NaiadError";
  kind:
    | "parse"
    | "unknown_diagram"
    | "unsupported_diagram"
    | "unsupported_format"
    | "invalid_options"
    | "internal";
  diagnostics?: Diagnostic[];
  diagram?: string;
  format?: string;
}

/**
 * Renders a Mermaid diagram to an SVG document. Warnings are dropped; `renderWithWarnings`
 * returns them.
 *
 * Throws a `NaiadError` when the source cannot be rendered or `options` is invalid.
 */
export function render(source: string, options?: Options | null): string;

/** What `renderWithWarnings` returns. */
export interface Rendered {
  svg: string;
  /**
   * What was dropped or ignored on the way: refused links, dropped styles, config in the
   * source that does not apply (`CONFIG_UNKNOWN_KEY`, `CONFIG_SECURE_KEY`, …), unknown option
   * keys (`OPTION_UNKNOWN`), …
   */
  warnings: Diagnostic[];
}

/** `render`, returning the warnings with the SVG. Throws as `render` does. */
export function renderWithWarnings(source: string, options?: Options | null): Rendered;

/**
 * Renders a Mermaid diagram to a flat SVG document (naiad's own, not Mermaid's output): every
 * theme colour is a literal value instead of a CSS variable and the root has a fixed size, for
 * SVG renderers without CSS custom properties (resvg, a native UI). `theme: "auto"` draws the
 * light colours. Throws as `render` does.
 */
export function renderFlatSvg(source: string, options?: Options | null): string;

/** `renderFlatSvg`, returning the SVG with the warnings. Throws as it does. */
export function renderFlatSvgWithWarnings(source: string, options?: Options | null): Rendered;

/**
 * Draws a Mermaid diagram as text in character cells (Mermaid's `format: 'ascii'`):
 * flowcharts, sequence diagrams, ER, info, packet, kanban and ishikawa diagrams. `\n` line ends, no trailing
 * spaces. The `ascii` options pick the glyphs, spacing and width.
 *
 * Throws a `NaiadError` as `render` does, with kind `"unsupported_format"` for a type
 * without a text form.
 */
export function renderAscii(source: string, options?: Options | null): string;

/** What `renderAsciiWithWarnings` returns. */
export interface TextRendered {
  text: string;
  /** The widest line in cells (a wide character takes 2). */
  columns: number;
  /** The number of lines. */
  rows: number;
  /**
   * What text output dropped (`ASCII_DROPPED`, `ASCII_SHAPE`, `ASCII_ROUTE`,
   * `ASCII_TOO_WIDE`) and the warnings `renderWithWarnings` gives.
   */
  warnings: Diagnostic[];
}

/** `renderAscii`, returning the size and warnings with the text. Throws as it does. */
export function renderAsciiWithWarnings(source: string, options?: Options | null): TextRendered;
"#;

#[cfg(feature = "raster")]
#[wasm_bindgen(typescript_custom_section)]
const TS_RASTER_TYPES: &'static str = r#"
/** The `raster` options, read by `renderImage` (naiad's own; this build has the `raster` feature). */
export interface RasterOptions {
  /** Pixels per SVG unit, above 0 (default 1; 2 for high-density screens). */
  scale?: number | null;
  /** The image width in pixels (1 to 16384); wins over `scale`. */
  width?: number | null;
  /** The background, a CSS colour (default `white`); `transparent` keeps a PNG see-through. */
  background?: string | null;
  /** JPEG quality, 1 to 100 (default 90). */
  quality?: number | null;
}

/**
 * Draws a Mermaid diagram as a PNG or JPEG image. `options.raster` (a `RasterOptions`) sets
 * the scale, width, background and quality. Text is drawn with the built-in Liberation Sans
 * (Arial's metrics); `fonts` adds font files (TrueType or OpenType) for other families.
 * `theme: "auto"` draws the light colours. Throws as `render` does, and a `NaiadError` with
 * kind `"invalid_options"` for an unknown format.
 */
export function renderImage(
  source: string,
  format: "png" | "jpeg" | "jpg",
  options?: (Options & { raster?: RasterOptions | null }) | null,
  fonts?: Uint8Array[] | null,
): Uint8Array;

/** What `renderImageWithWarnings` returns. */
export interface ImageRendered {
  /** The PNG or JPEG file. */
  data: Uint8Array;
  width: number;
  height: number;
  /**
   * The warnings `renderWithWarnings` gives and the image's own: `RASTER_OPTION`,
   * `RASTER_IMAGE_SKIPPED` (images are not fetched), `RASTER_HTML_SKIPPED` and `RASTER_TOO_LARGE`.
   */
  warnings: Diagnostic[];
}

/** `renderImage`, returning the size and warnings with the image. Throws as it does. */
export function renderImageWithWarnings(
  source: string,
  format: "png" | "jpeg" | "jpg",
  options?: (Options & { raster?: RasterOptions | null }) | null,
  fonts?: Uint8Array[] | null,
): ImageRendered;
"#;

/// Draws a Mermaid diagram as a PNG or JPEG image. Its TypeScript signature is in
/// `TS_RASTER_TYPES`.
#[cfg(feature = "raster")]
#[wasm_bindgen(js_name = renderImage, skip_typescript)]
pub fn render_image(
    source: &str,
    format: &str,
    options: Option<JsValue>,
    fonts: Option<Vec<js_sys::Uint8Array>>,
) -> Result<js_sys::Uint8Array, JsValue> {
    render_image_inner(source, format, options, fonts).map(|r| r.data.as_slice().into())
}

/// [`render_image`], returning `{ data, width, height, warnings }`.
#[cfg(feature = "raster")]
#[wasm_bindgen(js_name = renderImageWithWarnings, skip_typescript)]
pub fn render_image_with_warnings(
    source: &str,
    format: &str,
    options: Option<JsValue>,
    fonts: Option<Vec<js_sys::Uint8Array>>,
) -> Result<JsValue, JsValue> {
    let rendered = render_image_inner(source, format, options, fonts)?;
    let serializer = serde_wasm_bindgen::Serializer::json_compatible();
    let to_js = |e: serde_wasm_bindgen::Error| JsValue::from(js_sys::Error::new(&e.to_string()));
    let out = js_sys::Object::new();
    let data: js_sys::Uint8Array = rendered.data.as_slice().into();
    let set = |key: &str, value: &JsValue| js_sys::Reflect::set(&out, &key.into(), value);
    set("data", &data)?;
    set("width", &rendered.width.into())?;
    set("height", &rendered.height.into())?;
    set(
        "warnings",
        &rendered.warnings.serialize(&serializer).map_err(to_js)?,
    )?;
    Ok(out.into())
}

#[cfg(feature = "raster")]
fn render_image_inner(
    source: &str,
    format: &str,
    options: Option<JsValue>,
    fonts: Option<Vec<js_sys::Uint8Array>>,
) -> Result<naiad::ImageRendered, JsValue> {
    let options = read_options(options)?;
    let Some(format) = naiad::ImageFormat::from_name(format) else {
        let message = format!("unknown image format {format:?}; use \"png\" or \"jpeg\"");
        return Err(naiad_error(
            &message,
            &InvalidOptions {
                kind: "invalid_options",
                message: &message,
            },
        ));
    };
    let fonts: Vec<Vec<u8>> = fonts
        .unwrap_or_default()
        .iter()
        .map(|f| f.to_vec())
        .collect();
    let fonts: Vec<&[u8]> = fonts.iter().map(Vec::as_slice).collect();
    let mut result = naiad::render_image_with_fonts(source, &options, format, &fonts);
    naiad::convert_result_ranges(source, &mut result, OffsetUnit::Utf16);
    result.map_err(|e| naiad_error(&e.to_string(), &e))
}

/// Renders a Mermaid diagram to an SVG document.
///
/// Throws a `NaiadError` when the source cannot be rendered or `options` is invalid. Its
/// TypeScript signature is in `TS_TYPES`, which wasm-bindgen cannot express (an optional
/// parameter with a custom type).
#[wasm_bindgen(skip_typescript)]
pub fn render(source: &str, options: Option<JsValue>) -> Result<String, JsValue> {
    render_inner(source, options).map(|r| r.svg)
}

/// [`render`], returning `{ svg, warnings }`.
#[wasm_bindgen(js_name = renderWithWarnings, skip_typescript)]
pub fn render_with_warnings(source: &str, options: Option<JsValue>) -> Result<JsValue, JsValue> {
    let rendered = render_inner(source, options)?;
    let serializer = serde_wasm_bindgen::Serializer::json_compatible();
    rendered
        .serialize(&serializer)
        .map_err(|e| JsValue::from(js_sys::Error::new(&e.to_string())))
}

/// Renders a Mermaid diagram to a flat SVG document (`naiad::render_flat_svg`). Its
/// TypeScript signature is in `TS_TYPES`.
#[wasm_bindgen(js_name = renderFlatSvg, skip_typescript)]
pub fn render_flat_svg(source: &str, options: Option<JsValue>) -> Result<String, JsValue> {
    render_flat_inner(source, options).map(|r| r.svg)
}

/// [`render_flat_svg`], returning `{ svg, warnings }`.
#[wasm_bindgen(js_name = renderFlatSvgWithWarnings, skip_typescript)]
pub fn render_flat_svg_with_warnings(
    source: &str,
    options: Option<JsValue>,
) -> Result<JsValue, JsValue> {
    let rendered = render_flat_inner(source, options)?;
    let serializer = serde_wasm_bindgen::Serializer::json_compatible();
    rendered
        .serialize(&serializer)
        .map_err(|e| JsValue::from(js_sys::Error::new(&e.to_string())))
}

fn render_flat_inner(source: &str, options: Option<JsValue>) -> Result<naiad::Rendered, JsValue> {
    let options = read_options(options)?;
    let mut result = naiad::render_flat_svg_with_warnings(source, &options);
    naiad::convert_result_ranges(source, &mut result, OffsetUnit::Utf16);
    result.map_err(|e| naiad_error(&e.to_string(), &e))
}

/// Draws a Mermaid diagram as text. Its TypeScript signature is in `TS_TYPES`.
#[wasm_bindgen(js_name = renderAscii, skip_typescript)]
pub fn render_ascii(source: &str, options: Option<JsValue>) -> Result<String, JsValue> {
    render_ascii_inner(source, options).map(|r| r.text)
}

/// [`render_ascii`], returning `{ text, columns, rows, warnings }`.
#[wasm_bindgen(js_name = renderAsciiWithWarnings, skip_typescript)]
pub fn render_ascii_with_warnings(
    source: &str,
    options: Option<JsValue>,
) -> Result<JsValue, JsValue> {
    let rendered = render_ascii_inner(source, options)?;
    let serializer = serde_wasm_bindgen::Serializer::json_compatible();
    rendered
        .serialize(&serializer)
        .map_err(|e| JsValue::from(js_sys::Error::new(&e.to_string())))
}

fn render_ascii_inner(
    source: &str,
    options: Option<JsValue>,
) -> Result<naiad::TextRendered, JsValue> {
    let options = read_options(options)?;
    let mut result = naiad::render_ascii_with_warnings(source, &options);
    naiad::convert_result_ranges(source, &mut result, OffsetUnit::Utf16);
    result.map_err(|e| naiad_error(&e.to_string(), &e))
}

fn render_inner(source: &str, options: Option<JsValue>) -> Result<naiad::Rendered, JsValue> {
    let options = read_options(options)?;
    let mut result = naiad::render_with_warnings(source, &options);
    naiad::convert_result_ranges(source, &mut result, OffsetUnit::Utf16);
    result.map_err(|e| naiad_error(&e.to_string(), &e))
}

fn read_options(options: Option<JsValue>) -> Result<naiad::Options, JsValue> {
    Ok(
        match options.filter(|o| !o.is_null() && !o.is_undefined()) {
            None => naiad::Options::default(),
            // Straight from the JS value, so `Infinity` and `NaN` reach the config as numbers
            // (JSON has neither). That reads only known keys, so the unknown ones, and a
            // section's `markdownAlwaysOn`, come from a JSON copy.
            Some(options) => {
                let json_copy =
                    serde_wasm_bindgen::from_value::<serde_json::Value>(options.clone())
                        .ok()
                        .and_then(|json| naiad::Options::from_json_value(json).ok())
                        .unwrap_or_default();
                naiad::Options::from_deserializer(serde_wasm_bindgen::Deserializer::from(options))
                    .map(|mut o| {
                        o.adopt_json_copy(json_copy);
                        o
                    })
                    .map_err(|e| {
                        let message = format!("invalid naiad options: {e}");
                        naiad_error(
                            &message,
                            &InvalidOptions {
                                kind: "invalid_options",
                                message: &message,
                            },
                        )
                    })?
            }
        },
    )
}

/// The diagram type `source` is written in (`"pie"`, `"flowchart"`, …), or `undefined`.
///
/// A type can be detected even when this build cannot render it yet.
#[wasm_bindgen]
pub fn detect(source: &str) -> Option<String> {
    naiad::detect(source).map(str::to_owned)
}

/// The Mermaid release whose output naiad reproduces, such as `"13.0.0-alpha.3"`.
#[wasm_bindgen(js_name = upstreamMermaidVersion)]
pub fn upstream_mermaid_version() -> String {
    naiad::UPSTREAM_MERMAID_VERSION.to_owned()
}

/// The version of naiad.
#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}

/// An `Error` named `NaiadError` with the fields of `data` (`kind`, `diagnostics`, …) on it.
fn naiad_error(message: &str, data: &impl Serialize) -> JsValue {
    let error = js_sys::Error::new(message);
    error.set_name("NaiadError");
    let serializer = serde_wasm_bindgen::Serializer::json_compatible();
    if let Ok(fields) = data.serialize(&serializer) {
        // Copies `kind`, `diagnostics`, `diagram` and `format` onto the error object.
        let _ = js_sys::Object::assign(error.as_ref(), &fields.unchecked_into());
    }
    error.into()
}

/// The error data for options that do not deserialize.
#[derive(Serialize)]
struct InvalidOptions<'a> {
    kind: &'static str,
    message: &'a str,
}
