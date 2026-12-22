// Tests for @naiad-rs/web, run against the built package in pkg/ with `node --test test/`.
// Every test runs twice: through the Node entry and through the web build, initialized
// from bytes, so both builds the package ships are covered.
import assert from "node:assert/strict";
import { readFileSync, readdirSync, existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const pkg = join(here, "..", "pkg");
const conformance = join(here, "..", "..", "..", "conformance");

const node = await import(join(pkg, "node.mjs"));
await node.default();
const web = await import(join(pkg, "web", "naiad.js"));
web.initSync({ module: readFileSync(join(pkg, "web", "naiad_bg.wasm")) });

const PETS = 'pie title Pets\n  "Dogs" : 386\n  "Cats" : 85\n  "Rats" : 15';
// The render id shows up in the ids of the accessibility elements.
const ACCESSIBLE = 'pie\n  accTitle: Pets\n  "Dogs" : 386\n  "Cats" : 85';

it("ships a README without GitHub alerts, which npmjs.com does not draw", () => {
  const readme = readFileSync(join(pkg, "README.md"), "utf8");
  assert.doesNotMatch(readme, /^> \[!/m);
  assert.match(readme, /^> \*\*Note\*\*\n>\n> naiad is still young\./m);
});

function thrown(fn) {
  try {
    fn();
  } catch (e) {
    return e;
  }
  assert.fail("expected an error");
}

for (const [entry, naiad] of [["node", node], ["web", web]]) {
  describe(`@naiad-rs/web (${entry})`, () => {
    // Only in builds with the `raster` feature (NAIAD_WASM_FEATURES=raster ./build.sh).
    it("draws images", { skip: !naiad.renderImage && "built without raster" }, () => {
      const png = naiad.renderImage(PETS, "png");
      assert.ok(png instanceof Uint8Array);
      assert.deepEqual([...png.subarray(1, 4)], [0x50, 0x4e, 0x47]);
      const out = naiad.renderImageWithWarnings(PETS, "jpeg", { raster: { width: 100, quality: 0 } });
      assert.deepEqual([...out.data.subarray(0, 3)], [0xff, 0xd8, 0xff]);
      assert.equal(out.width, 100);
      assert.deepEqual(out.warnings.map((w) => w.code), ["RASTER_OPTION"]);
      assert.equal(thrown(() => naiad.renderImage(PETS, "gif")).kind, "invalid_options");
      const junk = new TextEncoder().encode("not a font");
      assert.equal(naiad.renderImage(PETS, "png", null, [junk])[1], 0x50);
      assert.equal(thrown(() => naiad.renderImage("nope", "png")).kind, "unknown_diagram");
    });

    it("renders SVG", () => {
      assert.ok(naiad.render(PETS).startsWith("<svg"));
      assert.equal(naiad.render(PETS, null), naiad.render(PETS));
      assert.match(naiad.render(ACCESSIBLE), /id="naiad-title"/);
    });

    it("renders flat SVG", () => {
      const svg = naiad.renderFlatSvg(PETS, { theme: "dark" });
      assert.ok(svg.startsWith("<svg") && !svg.includes("var("));
      const out = naiad.renderFlatSvgWithWarnings(PETS, { theme: "dark", nope: 1 });
      assert.equal(out.svg, svg);
      assert.deepEqual(out.warnings.map((w) => w.code), ["OPTION_UNKNOWN"]);
      assert.equal(thrown(() => naiad.renderFlatSvg("nope")).kind, "unknown_diagram");
    });

    it("applies themes", () => {
      const svg = naiad.render(PETS, { theme: "dark", themeVariables: { pie1: "#123456" } });
      assert.match(svg, /--mermaid-pie1,#123456/);
      const { warnings } = naiad.renderWithWarnings(PETS, { theme: "nope" });
      assert.deepEqual(warnings.map((w) => w.code), ["THEME_UNAVAILABLE"]);
    });

    it("applies options", () => {
      assert.match(naiad.render(ACCESSIBLE, { id: "chart" }), /id="chart-title"/);
      assert.notEqual(naiad.render(PETS, { pie: { legendPosition: "bottom" } }), naiad.render(PETS));
    });

    it("rejects invalid options", () => {
      const e = thrown(() => naiad.render(PETS, { pie: "top" }));
      assert.equal(e.name, "NaiadError");
      assert.equal(e.kind, "invalid_options");
      assert.match(e.message, /invalid naiad options/);
    });

    it("takes limits, Infinity for none", () => {
      const big = PETS + "\n%% " + "x".repeat(50000) + "\n";
      assert.equal(thrown(() => naiad.render(big)).diagnostics[0].code, "SOURCE_LIMIT");
      for (const none of [Infinity, null]) {
        assert.match(naiad.render(big, { limits: { maxSourceLength: none } }), /^<svg/);
      }
      assert.equal(thrown(() => naiad.render(PETS, { maxTextSize: 10 })).kind, "parse");
      for (const bad of [-1, NaN, "5"]) {
        assert.equal(thrown(() => naiad.render(PETS, { limits: { maxEdges: bad } })).kind, "invalid_options");
      }
    });

    it("takes securityLevel and linkSchemes", () => {
      const src = 'flowchart LR\n  A --> B\n  click A "ftp://example.com/a"';
      assert.doesNotMatch(naiad.render(src), /ftp:/);
      assert.match(naiad.render(src, { linkSchemes: ["ftp"] }), /ftp:\/\/example.com\/a/);
      const { warnings } = naiad.renderWithWarnings(src, { securityLevel: "sandbox" });
      assert.deepEqual(warnings.map((w) => w.code), ["SECURITY_LEVEL", "URL_REFUSED"]);
    });

    it("takes iconPacks", () => {
      const src = 'flowchart LR\n  a["fa:fa-my_car Car"]';
      const iconPacks = [{ name: "fa", icons: { icons: { my_car: { body: '<path d="M0 0h16v16H0z"/>' } } } }];
      assert.doesNotMatch(naiad.render(src), /M0 0h16v16H0z/);
      assert.match(naiad.render(src, { iconPacks }), /M0 0h16v16H0z/);
      const { warnings } = naiad.renderWithWarnings('flowchart LR\n  a["fab:fa-x"]', { iconPacks });
      assert.deepEqual(warnings.map((w) => w.code), ["ICON_NOT_RENDERED"]);
    });

    it("returns warnings", () => {
      const { svg, warnings } = naiad.renderWithWarnings(
        'flowchart TD\n  A --> B\n  click A "javascript:alert(1)"',
        { flowchrt: {} },
      );
      assert.match(svg, /^<svg/);
      assert.deepEqual(warnings.map((w) => w.code), ["OPTION_UNKNOWN", "URL_REFUSED"]);
      assert.deepEqual(naiad.renderWithWarnings(PETS).warnings, []);
    });

    it("reads non-finite numbers as upstream does", () => {
      // A non-finite textPosition falls back to the default, as upstream's optionsOf does.
      assert.equal(naiad.render(PETS, { pie: { textPosition: NaN } }), naiad.render(PETS));
      assert.equal(thrown(() => naiad.render(PETS, { pie: { textPosition: 1e308 } })).kind, "internal");
    });

    it("gives ranges that index JavaScript strings", () => {
      const source = 'pie\n"Dögs 😀" : -1';
      const r = thrown(() => naiad.render(source)).diagnostics[0].range;
      assert.equal(source.slice(r.start, r.end), "-1");
    });

    it("throws parse errors with diagnostics", () => {
      const e = thrown(() => naiad.render('pie\n"a" : -1'));
      assert.ok(e instanceof Error);
      assert.equal(e.name, "NaiadError");
      assert.equal(e.kind, "parse");
      assert.equal(e.diagnostics[0].code, "PIE_NEGATIVE_VALUE");
      assert.equal(e.diagnostics[0].severity, "error");
      assert.deepEqual(Object.keys(e.diagnostics[0].range).sort(), ["end", "start"]);
      assert.equal(e.message, e.diagnostics[0].message);
    });

    it("throws internal errors for options that cannot be drawn", () => {
      const e = thrown(() => naiad.render(PETS, { pie: { textPosition: 1e308 } }));
      assert.equal(e.name, "NaiadError");
      assert.equal(e.kind, "internal");
      assert.match(e.message, /Infinity/);
    });

    // Every type has a renderer: `swimlane-beta` draws as a flowchart on the swimlane layout.
    it("throws for unknown diagrams", () => {
      assert.match(naiad.render("swimlane-beta\n  a"), /cluster swimlane/);
      assert.equal(thrown(() => naiad.render("nope")).kind, "unknown_diagram");
    });

    it("draws text", () => {
      const out = naiad.renderAsciiWithWarnings("flowchart LR\n  A --> B", {
        ascii: { charset: "ascii", maxWidth: 3 },
      });
      assert.equal(out.text, "+---+\n| A |\n+-+-+\n  |\n  |\n  v\n+---+\n| B |\n+---+");
      assert.deepEqual([out.columns, out.rows], [5, 9]);
      assert.deepEqual(out.warnings.map((w) => w.code), ["ASCII_TOO_WIDE"]);
      const e = thrown(() => naiad.renderAscii(PETS));
      assert.equal(e.kind, "unsupported_format");
      assert.equal(e.diagram, "pie");
      assert.equal(e.format, "ascii");
    });

    it("detects diagram types", () => {
      assert.equal(naiad.detect(PETS), "pie");
      assert.equal(naiad.detect("graph TD\n A-->B"), "flowchart");
      assert.equal(naiad.detect("nope"), undefined);
      assert.equal(naiad.detect("gantt\n  title x"), "gantt");
    });

    it("reports versions", () => {
      const pinned = readFileSync(join(conformance, "UPSTREAM_VERSION"), "utf8").trim();
      assert.equal(naiad.upstreamMermaidVersion(), pinned);
      const { version } = JSON.parse(readFileSync(join(pkg, "package.json"), "utf8"));
      assert.equal(naiad.version(), version);
    });

    describe("conformance corpus", () => {
      for (const diagram of readdirSync(join(conformance, "corpus")).sort()) {
        const cases = readdirSync(join(conformance, "corpus", diagram))
          .filter((f) => f.endsWith(".mmd"))
          .sort();
        for (const file of cases) {
          const name = file.slice(0, -".mmd".length);
          it(`${diagram}/${name}`, () => {
            const source = readFileSync(join(conformance, "corpus", diagram, file), "utf8");
            const golden = join(conformance, "golden", diagram, `${name}.svg`);
            if (existsSync(golden)) {
              const expected = readFileSync(golden, "utf8").replace(/\n+$/, "");
              assert.equal(naiad.render(source), expected);
            } else {
              assert.ok(existsSync(join(conformance, "golden", diagram, `${name}.error.json`)));
              assert.equal(thrown(() => naiad.render(source)).name, "NaiadError");
            }
            const text = join(conformance, "golden", diagram, `${name}.txt`);
            if (existsSync(text)) {
              const expected = readFileSync(text, "utf8").replace(/\n$/, "");
              assert.equal(naiad.renderAscii(source), expected);
            }
          });
        }
      }
    });
  });
}
