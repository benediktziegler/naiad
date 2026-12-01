"""Tests for the naiad Python bindings. Run with `pytest` after `maturin develop`."""

from __future__ import annotations

import json
import pathlib
import shutil
import subprocess
import sys
import threading

import pytest

import naiad

ROOT = pathlib.Path(__file__).resolve().parents[3] / "conformance"
PETS = 'pie title Pets\n  "Dogs" : 386\n  "Cats" : 85\n  "Rats" : 15'
# The render id shows up in the ids of the accessibility elements.
ACCESSIBLE = 'pie\n  accTitle: Pets\n  "Dogs" : 386\n  "Cats" : 85'


def test_render_returns_svg() -> None:
    svg = naiad.render(PETS)
    assert svg.startswith("<svg")
    assert 'id="naiad-title"' in naiad.render(ACCESSIBLE)


def test_id_keyword_overrides_options() -> None:
    assert 'id="a-title"' in naiad.render(ACCESSIBLE, {"id": "a"})
    svg = naiad.render(ACCESSIBLE, {"id": "a"}, id="chart")
    assert 'id="chart-title"' in svg
    assert 'id="a-title"' not in svg


def test_options_are_applied() -> None:
    default = naiad.render(PETS)
    bottom = naiad.render(PETS, {"pie": {"legendPosition": "bottom"}})
    assert default != bottom


def test_themes() -> None:
    svg = naiad.render(PETS, {"theme": "dark", "themeVariables": {"pie1": "#123456"}})
    assert "--mermaid-pie1,#123456" in svg
    _, warnings = naiad.render_with_warnings(PETS, {"theme": "nope"})
    assert [w["code"] for w in warnings] == ["THEME_UNAVAILABLE"]


def test_invalid_options_raise_value_error() -> None:
    with pytest.raises(ValueError, match="invalid naiad options"):
        naiad.render(PETS, {"pie": "top"})
    with pytest.raises(naiad.InvalidOptionsError) as info:
        naiad.render(PETS, {"pie": "top"})
    assert info.value.kind == "invalid_options"


def test_limits() -> None:
    big = PETS + "\n%% " + "x" * 50_000 + "\n"
    with pytest.raises(naiad.ParseError) as info:
        naiad.render(big)
    assert info.value.diagnostics[0]["code"] == "SOURCE_LIMIT"
    for none in (None, float("inf")):
        assert naiad.render(big, {"limits": {"maxSourceLength": none}}).startswith("<svg")
    assert naiad.render(big, {"maxTextSize": float("inf")}).startswith("<svg")
    with pytest.raises(naiad.ParseError):
        naiad.render(PETS, {"maxTextSize": 10})
    with pytest.raises(naiad.InvalidOptionsError):
        naiad.render(PETS, {"limits": {"maxEdges": -1}})


def test_security_options() -> None:
    src = 'flowchart LR\n  A --> B\n  click A "ftp://example.com/a"'
    assert "ftp://" not in naiad.render(src)
    assert "ftp://example.com/a" in naiad.render(src, {"linkSchemes": ["ftp"]})
    _, warnings = naiad.render_with_warnings(src, {"securityLevel": "sandbox"})
    assert [w["code"] for w in warnings] == ["SECURITY_LEVEL", "URL_REFUSED"]


def test_icon_packs() -> None:
    src = 'flowchart LR\n  a["fa:fa-my_car Car"]'
    packs = [{"name": "fa", "icons": {"icons": {"my_car": {"body": '<path d="M0 0h16v16H0z"/>'}}}}]
    assert "M0 0h16v16H0z" not in naiad.render(src)
    assert "M0 0h16v16H0z" in naiad.render(src, {"iconPacks": packs})
    _, warnings = naiad.render_with_warnings('flowchart LR\n  a["fab:fa-x"]', {"iconPacks": packs})
    assert [w["code"] for w in warnings] == ["ICON_NOT_RENDERED"]
    with pytest.raises(naiad.InvalidOptionsError):
        naiad.render(src, {"iconPacks": [{"name": "fa"}]})


def test_render_with_warnings() -> None:
    svg, warnings = naiad.render_with_warnings(
        'flowchart TD\n  A --> B\n  click A "javascript:alert(1)"', {"flowchrt": {}}
    )
    assert svg.startswith("<svg")
    assert [w["code"] for w in warnings] == ["OPTION_UNKNOWN", "URL_REFUSED"]
    assert all(w["severity"] == "warning" for w in warnings)
    assert naiad.render_with_warnings(PETS).warnings == []


def test_ranges_index_python_strings() -> None:
    source = 'pie\n"Dögs 😀" : -1'
    with pytest.raises(naiad.ParseError) as info:
        naiad.render(source)
    r = info.value.diagnostics[0]["range"]
    assert source[r["start"] : r["end"]] == "-1"


def test_parse_error_carries_diagnostics() -> None:
    with pytest.raises(naiad.ParseError) as info:
        naiad.render('pie\n"a" : -1')
    err = info.value
    assert isinstance(err, naiad.NaiadError)
    assert err.kind == "parse"
    assert err.diagnostics[0]["code"] == "PIE_NEGATIVE_VALUE"
    assert err.diagnostics[0]["severity"] == "error"
    assert set(err.diagnostics[0]["range"]) == {"start", "end"}
    assert str(err) == err.diagnostics[0]["message"]


def test_unrenderable_options_raise_internal_error() -> None:
    with pytest.raises(naiad.InternalError) as info:
        naiad.render(PETS, {"pie": {"textPosition": 1e308}})
    assert info.value.kind == "internal"
    assert "Infinity" in str(info.value)


def test_unknown_and_experimental() -> None:
    # The package ships every diagram type, the experimental ones included, so no type is
    # unsupported: an event model renders, or fails to parse as in Mermaid 12.
    assert naiad.render("eventmodeling\n  tf 01 ui Cart").startswith("<svg")
    with pytest.raises(naiad.ParseError):
        naiad.render("eventmodeling\n  title T")
    with pytest.raises(naiad.UnknownDiagramError):
        naiad.render("nope")


def test_detect() -> None:
    assert naiad.detect(PETS) == "pie"
    assert naiad.detect("gantt\n  title x") == "gantt"
    assert naiad.detect("graph TD\n A-->B") == "flowchart"
    assert naiad.detect("nope") is None


def test_versions() -> None:
    pinned = (ROOT / "UPSTREAM_VERSION").read_text().strip()
    assert naiad.UPSTREAM_MERMAID_VERSION == pinned
    assert naiad.__version__


def test_renders_from_threads() -> None:
    results: list[str] = []
    threads = [threading.Thread(target=lambda: results.append(naiad.render(PETS))) for _ in range(8)]
    for t in threads:
        t.start()
    for t in threads:
        t.join()
    assert len(set(results)) == 1


CASES = sorted((ROOT / "corpus").glob("*/*.mmd"))


@pytest.mark.parametrize("case", CASES, ids=lambda p: f"{p.parent.name}/{p.stem}")
def test_conformance_corpus(case: pathlib.Path) -> None:
    golden = ROOT / "golden" / case.parent.name
    svg = golden / f"{case.stem}.svg"
    if not svg.exists():
        error = json.loads((golden / f"{case.stem}.error.json").read_text(encoding="utf-8"))
        try:
            _, warnings = naiad.render_with_warnings(case.read_text(encoding="utf-8"))
        except naiad.NaiadError:
            return
        # Mermaid 13 has no renderer for an experimental type this package draws.
        assert error["code"] == "UNSUPPORTED_DIAGRAM"
        assert "EXPERIMENTAL_DIAGRAM" in [w["code"] for w in warnings]
        return
    expected = svg.read_text(encoding="utf-8").rstrip("\n")
    assert naiad.render(case.read_text(encoding="utf-8")) == expected


@pytest.mark.parametrize("case", CASES, ids=lambda p: f"{p.parent.name}/{p.stem}")
def test_conformance_corpus_as_text(case: pathlib.Path) -> None:
    txt = ROOT / "golden" / case.parent.name / f"{case.stem}.txt"
    if not txt.exists():
        return
    expected = txt.read_text(encoding="utf-8").removesuffix("\n")
    assert naiad.render_ascii(case.read_text(encoding="utf-8")) == expected


def test_render_ascii() -> None:
    out = naiad.render_ascii_with_warnings(
        "flowchart LR\n  A --> B", {"ascii": {"charset": "ascii", "maxWidth": 3}}
    )
    assert out.text == "+---+\n| A |\n+-+-+\n  |\n  |\n  v\n+---+\n| B |\n+---+"
    assert (out.columns, out.rows) == (5, 9)
    assert [w["code"] for w in out.warnings] == ["ASCII_TOO_WIDE"]


def test_render_ascii_unsupported_format() -> None:
    with pytest.raises(naiad.UnsupportedFormatError) as info:
        naiad.render_ascii('pie\n  "a" : 1')
    assert (info.value.diagram, info.value.format) == ("pie", "ascii")


def test_error_data_is_json() -> None:
    with pytest.raises(naiad.NaiadError) as info:
        naiad.render("nope")
    assert json.loads(json.dumps(info.value.data)) == {"kind": "unknown_diagram"}


def test_render_flat() -> None:
    svg = naiad.render(PETS, {"theme": "dark"}, flat=True)
    assert svg.startswith("<svg") and "var(" not in svg
    assert "var(" in naiad.render(PETS)
    out = naiad.render_with_warnings(PETS, {"nope": 1}, flat=True)
    assert out.svg == naiad.render(PETS, flat=True)
    assert [w["code"] for w in out.warnings] == ["OPTION_UNKNOWN"]
    with pytest.raises(naiad.UnknownDiagramError):
        naiad.render("nope", flat=True)


def test_render_image() -> None:
    png = naiad.render_image(PETS)
    assert png.startswith(b"\x89PNG\r\n\x1a\n")
    out = naiad.render_image_with_warnings(
        PETS, "jpeg", {"raster": {"width": 200, "quality": 0}}
    )
    assert out.data.startswith(b"\xff\xd8\xff")
    assert out.width == 200
    assert [w["code"] for w in out.warnings] == ["RASTER_OPTION"]
    assert naiad.render_image(PETS, "jpg", fonts=[b"not a font"]).startswith(b"\xff\xd8")


def test_render_image_errors() -> None:
    with pytest.raises(naiad.InvalidOptionsError):
        naiad.render_image(PETS, "gif")  # type: ignore[arg-type]
    with pytest.raises(naiad.UnknownDiagramError):
        naiad.render_image("nope")
    with pytest.raises(TypeError):
        naiad.render_image(PETS, fonts=b"one font file")  # type: ignore[arg-type]


def run_cli(*args: str, stdin: str = "") -> subprocess.CompletedProcess[bytes]:
    return subprocess.run(
        [sys.executable, "-m", "naiad", *args],
        input=stdin.encode(),
        capture_output=True,
        check=False,
    )


def test_cli_renders_like_the_library() -> None:
    out = run_cli("render", "--id", "naiad", stdin=PETS)
    assert out.returncode == 0, out.stderr
    assert out.stdout.decode() == naiad.render(PETS) + "\n"


def test_cli_renders_a_case_to_its_golden(tmp_path: pathlib.Path) -> None:
    svg = tmp_path / "title.svg"
    out = run_cli("render", str(ROOT / "corpus/pie/title.mmd"), "-o", str(svg), "--id", "naiad")
    assert out.returncode == 0, out.stderr
    assert svg.read_text() == (ROOT / "golden/pie/title.svg").read_text()


def test_cli_text_image_and_detect(tmp_path: pathlib.Path) -> None:
    out = run_cli("render", "--format", "ascii", "--charset", "ascii", stdin="flowchart LR\n  A --> B")
    assert out.returncode == 0, out.stderr
    assert "+---+" in out.stdout.decode()
    png = tmp_path / "pets.png"
    assert run_cli("render", "-o", str(png), stdin=PETS).returncode == 0
    assert png.read_bytes()[:4] == b"\x89PNG"
    out = run_cli("detect", stdin=PETS)
    assert (out.returncode, out.stdout) == (0, b"pie\n")


def test_cli_exit_codes() -> None:
    out = run_cli("render", stdin="pie\n  \"Dogs\" 386")
    assert out.returncode == 1
    assert b"error[" in out.stderr
    out = run_cli("render", "--charset", "ascii", stdin=PETS)
    assert out.returncode == 2
    assert b"--charset applies to text output only" in out.stderr
    assert run_cli("--bogus").returncode == 2
    out = run_cli("--version")
    assert (out.returncode, out.stdout.decode()) == (0, f"naiad {naiad.__version__}\n")
    assert b"render" in run_cli("--help").stdout


def test_cli_checks_documentation_files(tmp_path: pathlib.Path) -> None:
    doc = tmp_path / "pets.md"
    doc.write_text("# Pets\n\n```mermaid\npie\n  \"Dogs\" 386\n```\n")
    out = run_cli("check", "--no-cache", "--isolated", "--output-format", "json", str(doc))
    assert out.returncode == 1, out.stderr
    (finding,) = [json.loads(line) for line in out.stdout.decode().splitlines()]
    assert (finding["code"], finding["start"]["line"], finding["diagram"]) == ("UNEXPECTED", 5, 0)
    doc.write_text("# Pets\n\n```mermaid\n" + PETS + "\n```\n")
    assert run_cli("check", "--no-cache", "--isolated", "-q", str(doc)).returncode == 0


def test_cli_main_takes_arguments(capfd: pytest.CaptureFixture[str]) -> None:
    from naiad.__main__ import main

    assert main(["--version"]) == 0
    assert capfd.readouterr().out == f"naiad {naiad.__version__}\n"


def test_cli_is_a_console_script() -> None:
    from importlib.metadata import entry_points

    (script,) = entry_points(group="console_scripts", name="naiad")
    assert script.value == "naiad.__main__:main"
    # Installed next to the interpreter (in a venv or a user install it is on PATH there).
    exe = shutil.which("naiad", path=str(pathlib.Path(sys.executable).parent))
    if exe is not None:
        out = subprocess.run([exe, "detect"], input=PETS.encode(), capture_output=True, check=False)
        assert (out.returncode, out.stdout) == (0, b"pie\n")
