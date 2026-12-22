# Releasing naiad

Every package shares one version: the crates, `pynaiad` (PyPI), `@naiad-rs/web` (npm), `naiad`
(Hex) and its NIF, and the C ABI archives. `scripts/version.sh` prints it, checks it and sets it.

## A release

The version and the changelog come from the commit messages (Conventional Commits) through
[commitizen](https://commitizen-tools.github.io/commitizen/), configured in `.cz.toml`. Since the
last `v*` tag, any `fix`, `perf` or `refactor` commit bumps the patch version and any `feat`
the minor version. Before 1.0 (`major_version_zero`), a breaking change (`!` after the type,
as in `feat(cli)!:`, or a `BREAKING CHANGE:` footer) bumps the minor version too. Other types
(`docs`, `test`, `build`, `chore`, ...) bump nothing on their own and stay out of the changelog.

Install commitizen once: `uv tool install commitizen` (or `pipx install commitizen`).

1. On an up-to-date `main` with a clean tree, preview the release:
   `cz bump --dry-run` prints the next version and its changelog entry. Until the first tag
   exists, add `--yes` (commitizen asks otherwise); the first release is 0.1.0, because `main`
   has `feat` commits.
2. `cz bump` (`cz bump --yes` the first time). It:
   - runs `scripts/version.sh --set X.Y.Z`, which writes the version to Cargo.toml, the NIF
     crate, mix.exs, npm/package.json and the four lock files and then checks them,
   - adds the release to `CHANGELOG.md`,
   - commits everything as `chore(release): naiad X.Y.Z` and creates the annotated tag `vX.Y.Z`.

   Look at the commit and `CHANGELOG.md`. To change something, undo it with
   `git tag -d vX.Y.Z && git reset --hard HEAD~1`, fix it and bump again.
3. Let CI check the release commit: push it to a branch (`git push origin HEAD:release/vX.Y.Z`)
   and open a pull request for it. A release changes `Cargo.toml`, so it runs every CI job, macOS included.
4. Once CI is green, push the same commit and the tag together:
   `git push --atomic origin HEAD:main vX.Y.Z`. Push it straight to `main` rather than with
   "Rebase and merge", which gives the commit a new hash, so the tag would point at a commit
   that is not on `main`. GitHub then marks the pull request as merged.
5. The tag starts four workflows. Each first runs `scripts/version.sh --check`, which fails
   when the tag is not `v<version>`.

Other bumps: `cz bump --prerelease rc` makes `X.Y.Z-rc.0` (then `-rc.1`, ...), `cz bump
--increment PATCH` forces the increment, and `cz bump 1.0.0` sets a version by hand. For 1.0,
remove `major_version_zero` from `.cz.toml` in the same change. `scripts/version.sh --set
X.Y.Z` still works on its own; tag the merged commit by hand then
(`git tag -a vX.Y.Z -m "naiad X.Y.Z"`).

| Workflow | File | Publishes | Needs |
| --- | --- | --- | --- |
| Release wheels | `release-wheels.yml` | `pynaiad` wheels + sdist to PyPI | environment `pypi`, PyPI trusted publisher |
| Release npm | `release-npm.yml` | `@naiad-rs/web` to npm's staging area | environment `npm`, npm trusted publisher; your approval |
| Release NIF | `release-nif.yml` | NIFs to the GitHub release, then `naiad` to Hex | environment `hex` with the `HEX_API_KEY` secret |
| Release C ABI | `release-ffi.yml` | `naiad-ffi-X.Y.Z-<target>` archives to the GitHub release | nothing |

6. Publish the crates (no workflow yet) from the tagged commit, with a crates.io token in
   `CARGO_REGISTRY_TOKEN`: `cargo publish --workspace` publishes the 39 crates in dependency
   order (`naiad-core`, the diagram crates and `naiad-raster`, `naiad-marked`, `naiad`,
   `naiad-cli`). crates.io takes 5 new crates at once and then one every 10 minutes, and
   updates 30 at once and then one a minute; cargo stops at the limit. For the first release,
   ask help@crates.io to raise the new-crate limit beforehand, or publish with
   `cargo publish -p <crate>` in that order, five at a time, ten minutes apart (about 6 hours).

npm holds the version until you approve it with 2FA: open **Staged Packages** on npmjs.com, or
run `npm stage list` and `npm stage approve <stage-id>`. If Release npm failed for a release, fix
it on `main` and run it there by hand with `stage` ticked, before the next version bump.

Run any release workflow by hand (workflow_dispatch) to build and test its packages without
publishing anything (leave `stage` off for Release npm).

## Hex docs without a release

Hex takes new documentation for a published version at any time. After fixing the Elixir
README or a `@doc` on main, run the **Hex docs** workflow (`hex-docs.yml`) by hand on main: it
rebuilds the docs and replaces those of the version in `mix.exs`, without touching the
package. Run it only while main documents the released version, since it publishes whatever
main says. Like a release, the upload may wait for approval on hex.pm; the job's log has
the link.

## First release only

- The repository must be public: Hex users download the NIF from the GitHub release, which a
  private repository does not serve, and GitHub Actions minutes are free only for public
  repositories.
- npm publishes `@naiad-rs/web` into the `naiad-rs` organization, which must exist on
  npmjs.com with your account as a member. npm sets a trusted publisher on the package's
  settings page, which exists only after the first publish. If Release npm fails at
  `npm stage publish`, download its `npm-package` artifact, run
  `npm publish naiad-rs-web-X.Y.Z.tgz --access public` once, then add the trusted publisher
  (organization or user `benediktziegler`, repository `naiad`, workflow `release-npm.yml`,
  environment `npm`). It needs only `npm stage publish`, which npm always allows.
- PyPI takes a pending publisher before the project exists; Hex creates the package on the
  first `mix hex.publish`.
