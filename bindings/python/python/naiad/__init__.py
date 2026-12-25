"""Render Mermaid v13 diagrams to SVG, text, PNG or JPEG, without a browser.

naiad is a Rust port of Mermaid (https://mermaid.js.org); this package is its Python binding.

>>> import naiad
>>> svg = naiad.render('pie title Pets\\n  "Dogs" : 386\\n  "Cats" : 85')
>>> svg.startswith("<svg")
True
>>> print(naiad.render_ascii("flowchart LR\\n  A --> B", {"ascii": {"charset": "ascii"}}))
+---+      +---+
| A +----->| B |
+---+      +---+
>>> naiad.render_image("flowchart LR\\n  A --> B", "png")[:4]
b'\\x89PNG'

naiad is a port of Mermaid, Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See
THIRD_PARTY_NOTICES in the distribution for Mermaid and the projects it builds on.
"""

from __future__ import annotations

import json
import math
from typing import Any, Literal, Mapping, NamedTuple, Optional, Sequence, TypedDict

from . import _naiad

__all__ = [
    "UPSTREAM_MERMAID_VERSION",
    "Diagnostic",
    "ImageRendered",
    "InternalError",
    "InvalidOptionsError",
    "NaiadError",
    "ParseError",
    "Range",
    "Rendered",
    "TextRendered",
    "UnknownDiagramError",
    "UnsupportedDiagramError",
    "UnsupportedFormatError",
    "__version__",
    "detect",
    "render",
    "render_ascii",
    "render_ascii_with_warnings",
    "render_image",
    "render_image_with_warnings",
    "render_with_warnings",
]

__version__: str = _naiad.VERSION
"""The version of naiad."""

UPSTREAM_MERMAID_VERSION: str = _naiad.UPSTREAM_MERMAID_VERSION
"""The Mermaid release whose output naiad reproduces, such as ``"13.0.0-alpha.3"``."""


class Range(TypedDict):
    """A half-open range ``[start, end)`` of code point offsets into the source, so
    ``source[start:end]`` is the text it points at."""

    start: int
    end: int


class Diagnostic(TypedDict):
    """One problem found in a diagram source."""

    code: str
    """Upstream's stable code, such as ``"UNEXPECTED"`` or ``"PIE_NEGATIVE_VALUE"``."""
    message: str
    severity: Literal["error", "warning"]
    range: Range


class NaiadError(Exception):
    """A render failed. The base class of every error :func:`render` raises.

    ``kind`` is ``"parse"``, ``"unknown_diagram"``, ``"unsupported_diagram"``,
    ``"unsupported_format"``, ``"invalid_options"`` or ``"internal"``, and ``data`` is the whole error as naiad
    serializes it.
    """

    kind: str
    data: dict[str, Any]

    def __init__(self, message: str, data: dict[str, Any]) -> None:
        super().__init__(message)
        self.kind = data.get("kind", "")
        self.data = data


class ParseError(NaiadError):
    """The source has errors. ``diagnostics`` lists every error and warning, in order."""

    diagnostics: list[Diagnostic]

    def __init__(self, message: str, data: dict[str, Any]) -> None:
        super().__init__(message, data)
        self.diagnostics = data.get("diagnostics", [])


class UnknownDiagramError(NaiadError):
    """No diagram type matched the source."""


class UnsupportedDiagramError(NaiadError):
    """The diagram type was recognized but is not supported by this build. See ``diagram``."""

    diagram: str

    def __init__(self, message: str, data: dict[str, Any]) -> None:
        super().__init__(message, data)
        self.diagram = data.get("diagram", "")


class UnsupportedFormatError(NaiadError):
    """The diagram type has no text form (:func:`render_ascii` covers flowcharts,
    sequence diagrams, ER, info, packet, kanban and ishikawa diagrams). See ``diagram`` and ``format``."""

    diagram: str
    format: str

    def __init__(self, message: str, data: dict[str, Any]) -> None:
        super().__init__(message, data)
        self.diagram = data.get("diagram", "")
        self.format = data.get("format", "")


class InternalError(NaiadError):
    """The diagram cannot be drawn for a reason outside the source, such as options that
    move a coordinate to infinity (upstream's ``INTERNAL``)."""


class InvalidOptionsError(NaiadError, ValueError):
    """The options are not valid: a known key has a value of the wrong type. Also a
    :class:`ValueError`."""


class Rendered(NamedTuple):
    """What :func:`render_with_warnings` returns."""

    svg: str
    """The SVG document."""
    warnings: list[Diagnostic]
    """What was dropped or ignored on the way (refused links, dropped styles, config naiad
    does not apply yet, unknown option keys, …), in the order found."""


class TextRendered(NamedTuple):
    """What :func:`render_ascii_with_warnings` returns."""

    text: str
    """The drawing: ``\\n`` line ends, no trailing spaces."""
    columns: int
    """The widest line in cells (a wide character takes 2)."""
    rows: int
    """The number of lines."""
    warnings: list[Diagnostic]
    """What text output dropped (``ASCII_DROPPED``, ``ASCII_SHAPE``, ``ASCII_ROUTE``,
    ``ASCII_TOO_WIDE``) and the warnings :func:`render_with_warnings` gives."""


class ImageRendered(NamedTuple):
    """What :func:`render_image_with_warnings` returns."""

    data: bytes
    """The PNG or JPEG file."""
    width: int
    """Width in pixels."""
    height: int
    """Height in pixels."""
    warnings: list[Diagnostic]
    """The warnings :func:`render_with_warnings` gives, and the image's own:
    ``RASTER_OPTION`` (a ``raster`` option that does not read), ``RASTER_IMAGE_SKIPPED``
    (``<image>`` elements are not fetched), ``RASTER_HTML_SKIPPED`` (HTML labels) and ``RASTER_TOO_LARGE`` (scaled down to fit)."""


def _error(data: dict[str, Any]) -> NaiadError:
    kind = data.get("kind")
    if kind == "parse":
        diagnostics = data.get("diagnostics") or []
        message = diagnostics[0]["message"] if diagnostics else "parse error"
        return ParseError(message, data)
    if kind == "unsupported_diagram":
        diagram = data.get("diagram", "")
        return UnsupportedDiagramError(
            f"the {diagram} diagram type is not supported by this build", data
        )
    if kind == "unsupported_format":
        diagram = data.get("diagram", "")
        fmt = data.get("format", "")
        return UnsupportedFormatError(
            f"the {diagram} diagram type cannot be rendered as {fmt}", data
        )
    if kind == "unknown_diagram":
        return UnknownDiagramError("no diagram type detected", data)
    if kind == "internal":
        return InternalError(data.get("message", "internal error"), data)
    if kind == "invalid_options":
        return InvalidOptionsError(data.get("message", "invalid naiad options"), data)
    return NaiadError(f"render failed: {data!r}", data)


_LIMIT_KEYS = (
    "maxSourceLength",
    "maxEdges",
    "maxNodes",
    "maxDepth",
    "maxOutputLength",
    "maxLayoutWork",
)


def _no_limit(value: Any) -> Any:
    # JSON has no Infinity: naiad reads ``null`` as no limit.
    return None if isinstance(value, float) and value == math.inf else value


def _options_json(opts: dict[str, Any]) -> Optional[str]:
    """The options as naiad's JSON, ``math.inf`` limits written as ``null`` (no limit)."""
    if not opts:
        return None
    opts = dict(opts)
    for key in ("maxTextSize", "maxEdges"):
        if key in opts:
            opts[key] = _no_limit(opts[key])
    limits = opts.get("limits")
    if isinstance(limits, Mapping):
        opts["limits"] = {k: _no_limit(v) if k in _LIMIT_KEYS else v for k, v in limits.items()}
    return json.dumps(opts)


def render(
    source: str,
    options: Optional[Mapping[str, Any]] = None,
    *,
    id: Optional[str] = None,  # noqa: A002 - matches the option's name
    flat: bool = False,
) -> str:
    """Render a Mermaid diagram to an SVG document.

    ``options`` takes the same keys as naiad's JSON options and Mermaid's config, in
    camelCase, for example ``{"pie": {"legendPosition": "bottom"}}`` or
    ``{"state": {"nodeSpacing": 80, "wrappingWidth": 160}}`` (the ``state`` section also takes
    ``useMaxWidth``, ``minNodeWidth``, ``rankSpacing`` and ``titleTopMargin``); ``er`` takes ``useMaxWidth``,
    ``diagramPadding``, ``minEntityWidth``, ``entityPadding``, ``nodeSpacing`` and
    ``rankSpacing``; ``journey`` takes ``useMaxWidth``, ``diagramMarginX``, ``diagramMarginY``,
    ``leftMargin``, ``maxLabelWidth``, ``width``, ``height``, ``taskMargin``,
    ``boxTextMargin``, ``taskFontFamily``, ``taskFontSize``, ``titleFontFamily``,
    ``titleFontSize``, ``titleColor``, ``sectionColours`` and ``actorColours``; ``timeline``
    takes ``useMaxWidth``, ``leftMargin``, ``padding`` and ``disableMulticolor``;
    ``quadrantChart`` takes ``useMaxWidth``, ``chartWidth``, ``chartHeight``, ``titleFontSize``,
    ``titlePadding``, ``quadrantPadding``, ``xAxisLabelPadding``, ``yAxisLabelPadding``,
    ``xAxisLabelFontSize``, ``yAxisLabelFontSize``, ``quadrantLabelFontSize``,
    ``quadrantTextTopPadding``, ``pointTextPadding``, ``pointLabelFontSize``, ``pointRadius``,
    ``xAxisPosition``, ``yAxisPosition``, ``quadrantInternalBorderStrokeWidth`` and
    ``quadrantExternalBorderStrokeWidth``; ``gantt`` takes ``useMaxWidth``, ``useWidth`` (the
    chart's width, 1200), ``titleTopMargin``, ``barHeight``, ``barGap``, ``topPadding``,
    ``rightPadding``, ``leftPadding``, ``gridLineStartPadding``, ``fontSize``,
    ``sectionFontSize``, ``numberSectionStyles``, ``axisFormat``, ``tickInterval``, ``topAxis``,
    ``displayMode``, ``weekday`` and ``theme`` (which beats the root ``theme``), and charts
    are scheduled at 2000-01-01T00:00:00Z, in UTC; ``gitGraph`` takes ``useMaxWidth``,
    ``titleTopMargin``, ``diagramPadding``, ``mainBranchName``, ``mainBranchOrder``,
    ``showBranches``, ``showCommitLabel``, ``rotateCommitLabel`` and ``parallelCommits``;
    ``xyChart`` takes ``useMaxWidth``, ``width``, ``height``, ``titleFontSize``,
    ``titlePadding``, ``showDataLabel``, ``showDataLabelOutsideBar``, ``showTitle``,
    ``showLegend``, ``legendFontSize``, ``legendPadding``, ``chartOrientation``,
    ``plotReservedSpacePercent``, ``xAxis`` and ``yAxis``; ``packet`` takes ``useMaxWidth``, ``rowHeight``, ``bitWidth``,
    ``bitsPerRow``, ``showBits``, ``bitOrder``, ``paddingX`` and ``paddingY``; ``radar`` takes
    ``useMaxWidth``, ``width``, ``height``, ``marginTop``, ``marginRight``, ``marginBottom``,
    ``marginLeft``, ``axisScaleFactor``, ``axisLabelFactor`` and ``curveTension``;
    ``treemap`` takes ``useMaxWidth``, ``padding``, ``diagramPadding``, ``showValues``,
    ``nodeWidth``, ``nodeHeight`` and ``valueFormat`` (a d3-format specifier); like
    Mermaid it accepts ``borderWidth``, ``valueFontSize`` and ``labelFontSize`` but does
    not use them; ``sankey`` takes ``useMaxWidth``, ``width``, ``height``, ``linkColor``,
    ``nodeAlignment``, ``showValues``, ``prefix``, ``suffix``, ``nodeWidth``,
    ``nodePadding``, ``labelStyle`` and ``nodeColors``; ``c4`` takes ``useMaxWidth``,
    ``diagramMarginX``, ``diagramMarginY``, ``c4ShapeMargin``, ``c4ShapePadding``,
    ``width``, ``nextLinePaddingX``, ``c4ShapeInRow``, ``c4BoundaryInRow``, ``wrap``, and
    per element type (and ``boundary``, ``message``) keys such as ``personFontSize``,
    ``personFontFamily``, ``personFontWeight``, ``person_bg_color`` and
    ``person_border_color``;
    ``requirement`` takes ``useMaxWidth`` (and accepts Mermaid 12's box keys, such as
    ``rect_fill``, unused; requirement lines are drawn with ``flowchart.curve``);
    ``architecture`` takes ``useMaxWidth``, ``padding`` and ``iconSize`` (and accepts
    ``fontSize`` and Mermaid 12's ``randomize``, ``nodeSeparation``,
    ``idealEdgeLengthMultiplier``, ``edgeElasticity``, ``numIter`` and ``seed``, unused);
    ``block`` takes ``useMaxWidth`` and ``padding`` (the space between blocks, 8, from 0
    to 1,000); ``kanban`` takes ``useMaxWidth``, ``padding``,
    ``sectionWidth`` and ``ticketBaseUrl``; ``mindmap``
    takes ``useMaxWidth``, ``padding``, ``maxNodeWidth``, ``colorBy`` (``"branch"`` or
    ``"depth"``) and ``layoutAlgorithm`` (Mermaid 12's, unused: the root ``layout`` picks the
    engine); ``cynefin``
    takes ``useMaxWidth``, ``width``, ``height``, ``padding``, ``showDomainDescriptions``,
    ``boundaryAmplitude`` and ``seed``; ``ishikawa`` takes ``useMaxWidth`` and
    ``diagramPadding``; ``venn`` takes ``useMaxWidth``, ``width``, ``height``, ``padding``,
    ``useDebugLayout`` and ``theme`` (Mermaid 12's per-diagram theme, which beats the root
    ``theme``); ``wardley-beta`` takes ``useMaxWidth``, ``width``, ``height``,
    ``padding``, ``nodeRadius``, ``nodeLabelOffset``, ``axisFontSize``, ``labelFontSize``,
    ``showGrid`` and ``theme`` (which beats the root ``theme``); ``railroad``, read by every railroad notation, takes ``useMaxWidth``, ``padding``,
    ``verticalSeparation``, ``horizontalSeparation``, ``arcRadius``, ``strokeWidth``,
    ``markerRadius``, ``fontSize``, ``fontFamily`` and the colours ``terminalFill``,
    ``terminalStroke``, ``terminalTextColor``, ``nonTerminalFill``, ``nonTerminalStroke``,
    ``nonTerminalTextColor``, ``lineColor``, ``markerFill``, ``specialFill``,
    ``specialStroke`` and ``ruleNameColor``; ``usecase`` takes ``useMaxWidth``,
    ``wrappingWidth``, ``minNodeWidth``, ``nodeSpacing``, ``rankSpacing``,
    ``diagramPadding``, ``actorFontSize``, ``actorFontFamily``, ``actorFontWeight``,
    ``usecaseFontSize``, ``usecaseFontFamily``, ``usecaseFontWeight``, ``colorScheme``
    (``"role"`` or ``"rotate"``), and ``theme`` and ``layout``, which beat the root ones; ``swimlane``, read
    by the ``swimlane`` layout (the default of ``swimlane-beta`` diagrams, which are
    flowcharts, and of any graph diagram with ``layout: "swimlane"``), takes ``lineHops``
    (``"arc"``, ``"gap"`` or ``False``, beating the root ``lineHops``),
    ``ignoreCrossLaneEdges``, ``optimizeRanksByCrossings`` and ``automaticLaneOrdering``,
    and for ``swimlane-beta`` its ``theme``, ``layout``, ``look``, ``useMaxWidth`` and
    ``useWidth`` beat the ``flowchart`` section's; ``grid``, read by ``layout: "grid"``,
    takes ``placements`` (ids to ``{"row": 1, "column": 2}``, with ``horizontalAlign`` and
    ``verticalAlign``), ``columns``, ``rowGap``, ``columnGap``, ``cellGap``,
    ``containerPadding``, ``titleGap``, ``horizontalAlign``, ``verticalAlign``, ``curve``,
    ``edgeCornerRadius`` and ``lineHops`` (naiad's own ``layout: "pinned"`` places flowchart
    nodes at their ``@{ x, y }``, steers lines by ``@{ from, to, via }`` and takes no options); ``treeView`` takes ``useMaxWidth``,
    ``rowIndent``, ``paddingX``, ``paddingY``, ``lineThickness``, ``showIcons``,
    ``defaultIconPack``, ``filenameIcons`` and ``extensionIcons``; ``agentflow`` takes
    ``nodeSpacing``, ``rankSpacing``, ``wrappingWidth``, ``minNodeWidth``,
    ``diagramPadding``, ``titleTopMargin`` and ``useMaxWidth`` (a length that does not read
    as one warns ``AGENTFLOW_CONFIG_INVALID``), and ``theme`` and ``layout``, which beat the
    root ones; agentflow diagrams read ``padding``, ``curve``, ``inheritDir`` and
    ``subGraphTitleMargin`` from the ``flowchart`` section;
    ``eventmodeling`` takes ``useMaxWidth`` and ``padding``, and ``rowHeight``, which
    nothing reads; ``json`` takes ``maxValueWidth``, ``collapseDepth`` and
    ``useMaxWidth``); ``zenuml`` takes ``actorMargin``, ``mirrorActors``,
    ``showSequenceNumbers``, ``useMaxWidth`` and ``markdownAlwaysOn``.
    ``fontSize`` (top level, default 16) only changes timelines, whose box heights scale
    with it. ``theme`` picks one of Mermaid's themes (``"default"`` by default,
    ``"classic"``, ``"dark"``, ``"forest"``, ``"neutral"``, ``"base"``, ``"neo"``, ``"auto"``,
    …), ``themeVariables`` overrides its values (``{"primaryColor": "#ffd6a5"}``), and
    ``fontFamily`` sets ``themeVariables.fontFamily`` unless that is set. ``layout`` names the
    layout of flowcharts, class, state and ER diagrams and mindmaps (``"layered"``, alias
    ``"dagre"``, is built in, and mindmaps' default ``"tree"``; others warn and use the
    diagram's default), ``wrap`` (``True``) wraps sequence diagram
    labels, and ``lineHops`` (``True``, ``"arc"`` or ``"gap"``) makes crossing edge lines
    hop over each other. The integrator's ``limits`` (``maxSourceLength``, default 50,000
    UTF-16 code units of source; ``maxEdges``, 5,000; ``maxNodes``, 10,000; ``maxDepth``,
    100; ``maxOutputLength``, 4,000,000 code units of output; ``maxLayoutWork``, 1,500,000
    layout steps) bound a render, and Mermaid 12's top-level ``maxTextSize`` and ``maxEdges``
    set the first two unless ``limits`` does: each is a non-negative number, or ``None`` or
    ``math.inf`` for no limit, and a breach raises :class:`ParseError` with
    ``SOURCE_LIMIT``, ``EDGE_LIMIT``, ``NODE_LIMIT``, ``DEPTH_LIMIT``, ``OUTPUT_LIMIT`` or
    ``LAYOUT_LIMIT``. ``securityLevel`` (``"strict"``, the default, or ``"stricter"``, which allows
    only relative links and images; other values warn ``SECURITY_LEVEL`` and act as ``"strict"``)
    and ``linkSchemes`` (the lowercase schemes links may use instead of ``http``, ``https``
    and ``mailto``) decide which links are kept; refused ones warn ``URL_REFUSED``.
    ``output`` with ``cssVariables`` ``False`` writes theme colours, lengths, fonts and
    filters as values instead of CSS variables, as Mermaid does. ``iconPacks`` (a list of
    ``{"name": ..., "icons": ...}``, ``icons`` a pack's Iconify JSON) turns on Mermaid's icons
    extension: icons in labels (``fa:fa-car``) and icon shapes draw the packs' glyphs. Config in the source (front matter ``config`` and ``%%{init}%%`` directives) is
    merged over ``options``, as Mermaid merges it; it cannot set the integrator's keys. ``id`` is the
    render id, the prefix of element ids inside the SVG (default ``"naiad"``); it overrides
    ``options["id"]``. Warnings are dropped; :func:`render_with_warnings` returns them.

    ``flat=True`` (naiad's own, not Mermaid's output) writes every theme colour as a literal
    value instead of a CSS variable and gives the root a fixed size, for SVG renderers without
    CSS custom properties, such as resvg, CairoSVG or a native UI; ``theme: "auto"`` then
    draws the light colours.

    The render releases the GIL, so threads can render in parallel.

    Raises :class:`ParseError` when the source has errors, :class:`UnknownDiagramError` or
    :class:`UnsupportedDiagramError` when it cannot be rendered by this build,
    :class:`InternalError` when it cannot be drawn for another reason, and
    :class:`InvalidOptionsError` (a :class:`ValueError`) when ``options`` is invalid.
    """
    return render_with_warnings(source, options, id=id, flat=flat).svg


def render_with_warnings(
    source: str,
    options: Optional[Mapping[str, Any]] = None,
    *,
    id: Optional[str] = None,  # noqa: A002 - matches the option's name
    flat: bool = False,
) -> Rendered:
    """Like :func:`render`, but returns the SVG together with the warnings: refused links,
    dropped styles, config in the source that does not apply (``CONFIG_UNKNOWN_KEY``,
    ``CONFIG_SECURE_KEY``, …), unknown option keys (``OPTION_UNKNOWN``), and the like."""
    opts = dict(options) if options is not None else {}
    if id is not None:
        opts["id"] = id
    try:
        svg, warnings = _naiad.render(source, _options_json(opts), flat)
    except _naiad.RenderError as e:
        raise _error(json.loads(e.args[0])) from None
    return Rendered(svg, json.loads(warnings))


def render_ascii(source: str, options: Optional[Mapping[str, Any]] = None) -> str:
    """Draw a Mermaid diagram as text in character cells (Mermaid's ``format: 'ascii'``).

    Flowcharts, sequence diagrams, ER, info, packet, kanban and ishikawa diagrams have a text form. ``options``
    takes the same keys as :func:`render`; the ``ascii`` section picks the glyphs (``{"charset": "ascii"}`` for pure
    ASCII, Unicode box drawing by default), the spacing (``{"padding": "roomy"}``) and a width
    budget in columns (``{"maxWidth": 80}``: the layout tightens and may turn left-to-right
    drawings top-down; it is never cropped). The text has ``\\n`` line ends and no trailing
    spaces.

    Raises :class:`UnsupportedFormatError` for a diagram type without a text form, and
    otherwise what :func:`render` raises.
    """
    return render_ascii_with_warnings(source, options).text


def render_ascii_with_warnings(
    source: str, options: Optional[Mapping[str, Any]] = None
) -> TextRendered:
    """Like :func:`render_ascii`, but returns the text with its size and the warnings."""
    opts = dict(options) if options is not None else {}
    try:
        text, columns, rows, warnings = _naiad.render_ascii(
            source, _options_json(opts)
        )
    except _naiad.RenderError as e:
        raise _error(json.loads(e.args[0])) from None
    return TextRendered(text, columns, rows, json.loads(warnings))


def render_image(
    source: str,
    format: Literal["png", "jpeg", "jpg"] = "png",  # noqa: A002 - the usual name
    options: Optional[Mapping[str, Any]] = None,
    *,
    fonts: Optional[Sequence[bytes]] = None,
) -> bytes:
    """Draw a Mermaid diagram as a PNG or JPEG image (naiad's own; Mermaid draws SVG only).

    ``options`` takes the same keys as :func:`render`; the ``raster`` section sets the image:
    ``scale`` (pixels per SVG unit, default 1; 2 for high-density screens), ``width`` (pixels,
    wins over ``scale``), ``background`` (a CSS colour, default ``"white"``; ``"transparent"``
    for a see-through PNG) and ``quality`` (JPEG, 1 to 100, default 90). Text is drawn with the
    built-in Liberation Sans, which has Arial's metrics; ``fonts`` adds font files (TrueType or
    OpenType bytes) for other families. ``theme: "auto"`` draws the light colours.

    Raises what :func:`render` raises, and :class:`InvalidOptionsError` for an unknown
    ``format``.
    """
    return render_image_with_warnings(source, format, options, fonts=fonts).data


def render_image_with_warnings(
    source: str,
    format: Literal["png", "jpeg", "jpg"] = "png",  # noqa: A002 - the usual name
    options: Optional[Mapping[str, Any]] = None,
    *,
    fonts: Optional[Sequence[bytes]] = None,
) -> ImageRendered:
    """Like :func:`render_image`, but returns the image with its size and the warnings."""
    if isinstance(fonts, (bytes, bytearray, memoryview)):
        raise TypeError("fonts must be a sequence of font files, not one file: use [data]")
    opts = dict(options) if options is not None else {}
    try:
        data, width, height, warnings = _naiad.render_image(
            source,
            format,
            _options_json(opts),
            [bytes(f) for f in fonts] if fonts else None,
        )
    except _naiad.RenderError as e:
        raise _error(json.loads(e.args[0])) from None
    return ImageRendered(data, width, height, json.loads(warnings))


def detect(source: str) -> Optional[str]:
    """The diagram type ``source`` is written in (``"pie"``, ``"flowchart"``, …), or ``None``.

    A type can be detected even when this build cannot render it yet.
    """
    return _naiad.detect(source)
