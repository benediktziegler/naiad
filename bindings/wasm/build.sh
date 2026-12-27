#!/usr/bin/env bash
# Builds the npm package @naiad-rs/web into bindings/wasm/pkg.
#
# The package holds two wasm-pack builds of the same crate: `web` (ES module, for browsers,
# bundlers and Deno; call `await init()` first) and `nodejs` (loaded synchronously). The
# `exports` map in npm/package.json picks one; npm/node.mjs gives Node the same API as the
# web build, with `init` and `initSync` as no-ops.
#
#   ./build.sh                 # release build, optimized with wasm-opt
#   ./build.sh --release --no-opt   # release build without wasm-opt (no binaryen download)
#   ./build.sh --dev           # debug build, faster
#   NAIAD_WASM_FEATURES=raster ./build.sh   # with more cargo features (here PNG and JPEG output)
#   NAIAD_WASM_OPTIMIZE=size ./build.sh     # smaller and slower code (default: speed)
set -euo pipefail
cd "$(dirname "$0")"

args=("$@")
if [[ ${#args[@]} -eq 0 ]]; then args=(--release); fi

cargo_args=()
if [[ -n "${NAIAD_WASM_FEATURES:-}" ]]; then cargo_args=(-- --features "$NAIAD_WASM_FEATURES"); fi

case "${NAIAD_WASM_OPTIMIZE:-speed}" in
  speed) ;; # the workspace's release profile, opt-level 3
  size) export CARGO_PROFILE_RELEASE_OPT_LEVEL=z ;;
  *) echo "NAIAD_WASM_OPTIMIZE must be speed or size, not $NAIAD_WASM_OPTIMIZE" >&2; exit 2 ;;
esac

rm -rf pkg
wasm-pack build "${args[@]}" --target web --out-dir pkg/web --out-name naiad --no-pack "${cargo_args[@]}"
wasm-pack build "${args[@]}" --target nodejs --out-dir pkg/node --out-name naiad --no-pack "${cargo_args[@]}"
rm -f pkg/*/.gitignore
# The nodejs build is CommonJS inside a "type": "module" package.
echo '{ "type": "commonjs" }' > pkg/node/package.json

version=$(cargo metadata --format-version 1 --no-deps \
  | node -e 'let s="";process.stdin.on("data",d=>s+=d).on("end",()=>{const p=JSON.parse(s).packages.find(p=>p.name==="naiad-wasm");console.log(p.version)})')

cp npm/node.mjs npm/node.d.mts pkg/
cp ../../LICENSE ../../THIRD_PARTY_NOTICES pkg/
node -e '
  const fs = require("fs");
  const pkg = JSON.parse(fs.readFileSync("npm/package.json", "utf8"));
  pkg.version = process.argv[1];
  fs.writeFileSync("pkg/package.json", JSON.stringify(pkg, null, 2) + "\n");
  // npmjs.com prints GitHub alerts (`> [!WARNING]`) literally; give it a quote with a title.
  const readme = fs.readFileSync("README.md", "utf8").replace(
    /^> \[!(NOTE|TIP|IMPORTANT|WARNING|CAUTION)\][ \t]*$/gm,
    (_, kind) => `> **${kind === "WARNING" || kind === "CAUTION" ? "⚠️ " : ""}${kind[0]}${kind.slice(1).toLowerCase()}**\n>`,
  );
  fs.writeFileSync("pkg/README.md", readme);
' "$version"
echo "built @naiad-rs/web $version in $(pwd)/pkg"
