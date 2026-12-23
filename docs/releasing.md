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

1. On a new branch from an up-to-date `main` with a clean tree, preview the release:
   `cz bump --dry-run` prints the next version and its changelog entry.
2. `cz bump`. It:
   - runs `scripts/version.sh --set X.Y.Z`, which writes the version to Cargo.toml, the NIF
     crate, mix.exs, npm/package.json and the four lock files and then checks them,
   - adds the release to `CHANGELOG.md`,
   - commits everything as `chore(release): naiad X.Y.Z`. It also makes a local tag and
     deletes it again (`post_bump_hooks`), because the tag belongs on the commit on `main`.

   Look at the commit and `CHANGELOG.md`. To change something, undo it with
   `git reset --hard HEAD~1`, fix it and bump again.
3. Push the branch and open a pull request with that commit as its last one. A release changes
   `Cargo.toml`, so it runs every CI job, macOS included.
4. Once CI is green, merge it with "Rebase and merge". **This publishes the release.** The
   `Release` workflow (`release.yml`) sees the commit title on `main`, creates the tag
   `vX.Y.Z` on the commit and starts the five workflows below on that tag.
5. Approve the npm and Hex uploads on their sites (see below).

If the merged commit was not the newest one of its push, nothing starts; push the tag by hand
then (`git tag -a vX.Y.Z -m "naiad X.Y.Z" <commit> && git push origin vX.Y.Z`), which starts the
same workflows. If one workflow failed, re-run its failed jobs. `Release` never starts them
twice for one tag.

Other bumps: `cz bump --prerelease rc` makes `X.Y.Z-rc.0` (then `-rc.1`, ...), `cz bump
--increment PATCH` forces the increment, and `cz bump 1.0.0` sets a version by hand. For 1.0,
remove `major_version_zero` from `.cz.toml` in the same change. `scripts/version.sh --set
X.Y.Z` still works on its own; commit it as `chore(release): naiad X.Y.Z` to have it released.

| Workflow | File | Publishes | Needs |
| --- | --- | --- | --- |
| Release wheels | `release-wheels.yml` | `pynaiad` wheels + sdist to PyPI | environment `pypi`, PyPI trusted publisher |
| Release npm | `release-npm.yml` | `@naiad-rs/web` to npm's staging area | environment `npm`, npm trusted publisher; your approval |
| Release NIF | `release-nif.yml` | NIFs to the GitHub release, then `naiad` to Hex | environment `hex` with the `HEX_API_KEY` secret |
| Release C ABI | `release-ffi.yml` | `naiad-ffi-X.Y.Z-<target>` archives to the GitHub release | nothing |
| Release crates | `release-crates.yml` | the 39 crates to crates.io | environment `crates`, a crates.io trusted publisher for each crate |

Each first runs `scripts/version.sh --check`, which fails when the tag is not `v<version>`.

`scripts/publish-crates.sh` publishes the crates in dependency order. It waits when crates.io
limits the rate and skips crates that have the version already, so a failed run can be re-run.
CI signs in with trusted publishing, so there is no stored token. Every crate needs this
repository, `release-crates.yml` and the environment `crates` as a trusted publisher, which
`scripts/trusted-publishing.sh` registers for the crates that lack it.

A **new** crate cannot start with trusted publishing. Before the first release that has it,
publish it by hand with a crates.io token (`cargo publish -p <crate>`), then run
`scripts/trusted-publishing.sh`.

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
