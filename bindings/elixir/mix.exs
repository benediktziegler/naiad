defmodule Naiad.MixProject do
  use Mix.Project

  @version "0.0.0"
  @source_url "https://github.com/benediktziegler/naiad"

  def project do
    [
      app: :naiad,
      version: @version,
      elixir: "~> 1.15",
      start_permanent: Mix.env() == :prod,
      deps: deps(),
      description:
        "Render Mermaid v13 diagrams to SVG without a browser: Elixir bindings for naiad, a Rust port of Mermaid.",
      package: package(),
      docs: docs(),
      source_url: @source_url
    ]
  end

  def application do
    [extra_applications: [:logger]]
  end

  defp deps do
    [
      {:rustler_precompiled, "~> 0.8"},
      # Only needed to build the NIF from source; see Naiad.Native.
      {:rustler, ">= 0.37.0", optional: true},
      {:ex_doc, ">= 0.0.0", only: :dev, runtime: false}
    ]
  end

  defp package do
    [
      licenses: ["MIT"],
      links: %{"GitHub" => @source_url},
      files: [
        "lib",
        "mix.exs",
        "checksum-*.exs",
        "README.md",
        "LICENSE",
        "THIRD_PARTY_NOTICES"
      ]
    ]
  end

  defp docs do
    [
      main: "readme",
      extras: ["README.md", "THIRD_PARTY_NOTICES"],
      source_ref: "v#{@version}",
      source_url: @source_url
    ]
  end
end
