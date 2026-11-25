defmodule Naiad.Native do
  @moduledoc false
  # The NIF (native/naiad_nif). Releases download a precompiled build for the platform from
  # the GitHub release of the same version, checked against checksum-Elixir.Naiad.Native.exs.
  #
  # It is built from source instead with `NAIAD_BUILD=1` from a checkout of the repository
  # (the NIF uses the naiad crates by path, so the Hex package cannot build it), and always
  # when this project is itself the one being compiled in dev or test. Building from
  # source needs Rust 1.91 or later and the `rustler` dependency.

  version = Mix.Project.config()[:version]

  force_build =
    System.get_env("NAIAD_BUILD") in ["1", "true"] or
      (Mix.Project.config()[:app] == :naiad and Mix.env() in [:dev, :test])

  use RustlerPrecompiled,
    otp_app: :naiad,
    crate: "naiad_nif",
    base_url: "https://github.com/benediktziegler/naiad/releases/download/v#{version}",
    force_build: force_build,
    version: version,
    nif_versions: ["2.15"],
    targets: ~w(
      aarch64-apple-darwin
      aarch64-unknown-linux-gnu
      aarch64-unknown-linux-musl
      arm-unknown-linux-gnueabihf
      riscv64gc-unknown-linux-gnu
      x86_64-apple-darwin
      x86_64-pc-windows-gnu
      x86_64-pc-windows-msvc
      x86_64-unknown-linux-gnu
      x86_64-unknown-linux-musl
    )

  def render(_source, _options, _flat), do: :erlang.nif_error(:nif_not_loaded)
  def render_ascii(_source, _options), do: :erlang.nif_error(:nif_not_loaded)
  def render_image(_source, _format, _options, _fonts), do: :erlang.nif_error(:nif_not_loaded)
  def detect(_source), do: :erlang.nif_error(:nif_not_loaded)
  def upstream_mermaid_version, do: :erlang.nif_error(:nif_not_loaded)
end
