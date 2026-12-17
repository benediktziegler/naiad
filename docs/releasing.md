# Releasing naiad

Every package shares one version: the crates, `pynaiad` (PyPI), `@naiad-rs/web` (npm), `naiad`
(Hex) and its NIF, and the C ABI archives. `scripts/version.sh` prints it, checks it and sets it.

## A release

1. On a branch: `scripts/version.sh --set X.Y.Z` (Cargo.toml, the NIF crate, mix.exs,
   npm/package.json and the four lock files), then `scripts/ci-local.sh`. Merge the PR.
2. Tag the merged commit on `main` and push the tag:
   `git tag -a vX.Y.Z -m "naiad X.Y.Z" && git push origin vX.Y.Z`.
3. The tag starts four workflows. Each first runs `scripts/version.sh --check`, which fails
   when the tag is not `v<version>`.

| Workflow | File | Publishes | Needs |
| --- | --- | --- | --- |
| Release wheels | `release-wheels.yml` | `pynaiad` wheels + sdist to PyPI | environment `pypi`, PyPI trusted publisher |
| Release npm | `release-npm.yml` | `@naiad-rs/web` to npm | environment `npm`, npm trusted publisher |
| Release NIF | `release-nif.yml` | NIFs to the GitHub release, then `naiad` to Hex | environment `hex` with the `HEX_API_KEY` secret |
| Release C ABI | `release-ffi.yml` | `naiad-ffi-X.Y.Z-<target>` archives to the GitHub release | nothing |

4. Publish the crates (no workflow yet) from the tagged commit, with a crates.io token in
   `CARGO_REGISTRY_TOKEN`: `cargo publish --workspace` publishes the 39 crates in dependency
   order (`naiad-core`, the diagram crates and `naiad-raster`, `naiad-marked`, `naiad`,
   `naiad-cli`). crates.io takes 5 new crates at once and then one every 10 minutes, and
   updates 30 at once and then one a minute; cargo stops at the limit. For the first release,
   ask help@crates.io to raise the new-crate limit beforehand, or publish with
   `cargo publish -p <crate>` in that order, five at a time, ten minutes apart (about 6 hours).

Run any release workflow by hand (workflow_dispatch) to build and test its packages without
publishing anything.

## First release only

- The repository must be public: Hex users download the NIF from the GitHub release, which a
  private repository does not serve, and GitHub Actions minutes are free only for public
  repositories.
- npm publishes `@naiad-rs/web` into the `naiad-rs` organization, which must exist on
  npmjs.com with your account as a member. npm sets a trusted publisher on the package's
  settings page, which exists only after the first publish. If Release npm fails at
  `npm publish`, download its `npm-package` artifact, run
  `npm publish naiad-rs-web-X.Y.Z.tgz --access public` once, then add the trusted publisher
  (organization or user `benediktziegler`, repository `naiad`, workflow `release-npm.yml`,
  environment `npm`).
- PyPI takes a pending publisher before the project exists; Hex creates the package on the
  first `mix hex.publish`.
