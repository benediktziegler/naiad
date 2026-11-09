"""Render Mermaid v13 diagrams to SVG, without a browser.

naiad is a Rust port of Mermaid (https://mermaid.js.org); this package is its Python binding.

>>> import naiad
>>> svg = naiad.render('pie title Pets\\n  "Dogs" : 386\\n  "Cats" : 85')
>>> svg.startswith("<svg")
True

naiad is a port of Mermaid, Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See
THIRD_PARTY_NOTICES in the distribution for Mermaid and the projects it builds on.
"""

from __future__ import annotations

import json
from typing import Any, Literal, Mapping, NamedTuple, Optional, TypedDict

from . import _naiad

__all__ = [
    "UPSTREAM_MERMAID_VERSION",
    "Diagnostic",
    "InternalError",
    "InvalidOptionsError",
    "NaiadError",
    "ParseError",
    "Range",
    "Rendered",
    "UnknownDiagramError",
    "UnsupportedDiagramError",
    "__version__",
    "detect",
    "render",
    "render_with_warnings",
]

__version__: str = _naiad.VERSION
"""The version of naiad."""

UPSTREAM_MERMAID_VERSION: str = _naiad.UPSTREAM_MERMAID_VERSION
"""The Mermaid release whose output naiad reproduces, such as ``"13.0.0-alpha.1"``."""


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
    ``"invalid_options"`` or ``"internal"``, and ``data`` is the whole error as naiad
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
    if kind == "unknown_diagram":
        return UnknownDiagramError("no diagram type detected", data)
    if kind == "internal":
        return InternalError(data.get("message", "internal error"), data)
    if kind == "invalid_options":
        return InvalidOptionsError(data.get("message", "invalid naiad options"), data)
    return NaiadError(f"render failed: {data!r}", data)


def render(
    source: str,
    options: Optional[Mapping[str, Any]] = None,
    *,
    id: Optional[str] = None,  # noqa: A002 - matches the option's name
) -> str:
    """Render a Mermaid diagram to an SVG document.

    ``options`` takes the same keys as naiad's JSON options and Mermaid's config, in
    camelCase, for example ``{"pie": {"legendPosition": "bottom"}}`` or
    ``{"state": {"nodeSpacing": 80, "wrappingWidth": 160}}`` (the ``state`` section also takes
    ``useMaxWidth``, ``minNodeWidth`` and ``rankSpacing``; ``er`` takes ``useMaxWidth``,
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
    ``quadrantExternalBorderStrokeWidth``; ``gantt``, read only by builds with the experimental
    ``gantt`` feature, takes Mermaid 12's keys such as ``barHeight``, ``axisFormat``,
    ``tickInterval``, ``topAxis`` and ``displayMode``).
    ``fontSize`` (top level, default 16) only changes timelines, whose box heights scale
    with it. ``theme`` picks one of Mermaid's themes (``"redux-color"`` by default,
    ``"default"``, ``"dark"``, ``"forest"``, ``"neutral"``, ``"base"``, ``"neo"``, ``"auto"``,
    …), ``themeVariables`` overrides its values (``{"primaryColor": "#ffd6a5"}``), and
    ``fontFamily`` sets ``themeVariables.fontFamily`` unless that is set. ``layout`` names the
    layout of flowcharts, class, state and ER diagrams (only ``"layered"``, alias ``"dagre"``,
    is built in; others warn and use it), and ``wrap`` (``True``) wraps sequence diagram
    labels. Config in the source (front matter ``config`` and ``%%{init}%%`` directives) is
    merged over ``options``, as Mermaid merges it. ``id`` is the
    render id, the prefix of element ids inside the SVG (default ``"naiad"``); it overrides
    ``options["id"]``. Warnings are dropped; :func:`render_with_warnings` returns them.

    The render releases the GIL, so threads can render in parallel.

    Raises :class:`ParseError` when the source has errors, :class:`UnknownDiagramError` or
    :class:`UnsupportedDiagramError` when it cannot be rendered by this build,
    :class:`InternalError` when it cannot be drawn for another reason, and
    :class:`InvalidOptionsError` (a :class:`ValueError`) when ``options`` is invalid.
    """
    return render_with_warnings(source, options, id=id).svg


def render_with_warnings(
    source: str,
    options: Optional[Mapping[str, Any]] = None,
    *,
    id: Optional[str] = None,  # noqa: A002 - matches the option's name
) -> Rendered:
    """Like :func:`render`, but returns the SVG together with the warnings: refused links,
    dropped styles, config in the source that does not apply (``CONFIG_UNKNOWN_KEY``,
    ``CONFIG_SECURE_KEY``, …), unknown option keys (``OPTION_UNKNOWN``), and the like."""
    opts = dict(options) if options is not None else {}
    if id is not None:
        opts["id"] = id
    try:
        svg, warnings = _naiad.render(source, json.dumps(opts) if opts else None)
    except _naiad.RenderError as e:
        raise _error(json.loads(e.args[0])) from None
    return Rendered(svg, json.loads(warnings))


def detect(source: str) -> Optional[str]:
    """The diagram type ``source`` is written in (``"pie"``, ``"flowchart"``, …), or ``None``.

    A type can be detected even when this build cannot render it yet.
    """
    return _naiad.detect(source)
