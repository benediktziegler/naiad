defmodule Naiad do
  @moduledoc """
  Render [Mermaid](https://mermaid.js.org) v13 diagrams to SVG, without a browser.

  naiad is a Rust port of Mermaid; this package runs it as a NIF on a dirty CPU scheduler.

      iex> {:ok, svg} = Naiad.render(~s(pie title Pets\\n  "Dogs" : 386\\n  "Cats" : 85))
      iex> String.starts_with?(svg, "<svg")
      true

  ## Options

  Options follow naiad's JSON options, which follow Mermaid's config. Pass a keyword list
  or a map; keys may be atoms or strings, in snake_case or camelCase:

      Naiad.render(source, id: "pets", pie: [legend_position: :bottom])
      Naiad.render(source, %{"pie" => %{"legendPosition" => "bottom"}})
      Naiad.render(source, state: [node_spacing: 80, wrapping_width: 160])

  The `state` section also takes `use_max_width`, `min_node_width` and `rank_spacing`. The
  `er` section takes `use_max_width`, `diagram_padding`, `min_entity_width`,
  `entity_padding`, `node_spacing` and `rank_spacing`. The `journey` section takes
  `use_max_width`, `diagram_margin_x`, `diagram_margin_y`, `left_margin`, `max_label_width`,
  `width`, `height`, `task_margin`, `box_text_margin`, `task_font_family`, `task_font_size`,
  `title_font_family`, `title_font_size`, `title_color`, `section_colours` and
  `actor_colours`. The `timeline` section takes `use_max_width`, `left_margin`, `padding`
  and `disable_multicolor`. The `quadrant_chart` section takes `use_max_width`, `chart_width`, `chart_height`, `title_font_size`, `title_padding`, `quadrant_padding`, `x_axis_label_padding`, `y_axis_label_padding`, `x_axis_label_font_size`, `y_axis_label_font_size`, `quadrant_label_font_size`, `quadrant_text_top_padding`, `point_text_padding`, `point_label_font_size`, `point_radius`, `x_axis_position`, `y_axis_position`, `quadrant_internal_border_stroke_width` and `quadrant_external_border_stroke_width`. The `gantt` section, read only by builds with the experimental `gantt` feature, takes Mermaid 12's keys such as `bar_height`, `axis_format`, `tick_interval`, `top_axis` and `display_mode`.

  `:id` is the render id, the prefix of element ids inside the SVG (default `"naiad"`).
  `:font_size` is Mermaid's root `fontSize` (default 16); only timelines read it, for their
  box heights. `:theme` picks one of Mermaid's themes (`"redux-color"` by default,
  `"default"`, `"dark"`, `"forest"`, `"neutral"`, `"base"`, `"neo"`, `"auto"`, …),
  `:theme_variables` overrides its values (`[primary_color: "#ffd6a5"]`), and `:font_family`
  sets the theme's font unless `:theme_variables` does. `:layout` names the layout of
  flowcharts, class, state and ER diagrams (only `"layered"`, alias `"dagre"`, is built in;
  others warn and use it), and `wrap: true` wraps sequence diagram labels. Config in the
  source (front matter `config` and `%%{init}%%` directives) is merged over the options, as
  Mermaid merges it.

  naiad is a port of Mermaid, Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See
  THIRD_PARTY_NOTICES for Mermaid and the projects it builds on.
  """

  @typedoc """
  A diagram type: one Mermaid v13 renders, or another type upstream detects (`:gantt`,
  `:gitGraph`, `:c4`, …), which fails to render with `:unsupported_diagram`.
  """
  @type diagram ::
          :flowchart
          | :sequence
          | :class
          | :state
          | :er
          | :journey
          | :timeline
          | :quadrantChart
          | :pie
          | atom()

  @doc """
  Renders a diagram to an SVG document.

  Returns `{:error, %Naiad.Error{}}` when the source has errors, its diagram type cannot be
  rendered by this build, or the options are invalid.
  """
  @spec render(String.t(), keyword() | map()) :: {:ok, String.t()} | {:error, Naiad.Error.t()}
  def render(source, options \\ []) when is_binary(source) do
    case render_with_warnings(source, options) do
      {:ok, svg, _warnings} -> {:ok, svg}
      {:error, error} -> {:error, error}
    end
  end

  @doc """
  Like `render/2`, but also returns the warnings: refused links, dropped styles, config in
  the source that does not apply (`"CONFIG_UNKNOWN_KEY"`, `"CONFIG_SECURE_KEY"`, …), unknown
  option keys (`"OPTION_UNKNOWN"`), and the like. Each is a `t:Naiad.Error.diagnostic/0`.
  """
  @spec render_with_warnings(String.t(), keyword() | map()) ::
          {:ok, String.t(), [Naiad.Error.diagnostic()]} | {:error, Naiad.Error.t()}
  def render_with_warnings(source, options \\ []) when is_binary(source) do
    case Naiad.Native.render(source, normalize(options)) do
      {:ok, svg, warnings} -> {:ok, svg, warnings}
      {:error, error} -> {:error, Naiad.Error.from_native(error)}
    end
  end

  @doc """
  Like `render/2`, but returns the SVG and raises `Naiad.Error` on failure.
  """
  @spec render!(String.t(), keyword() | map()) :: String.t()
  def render!(source, options \\ []) do
    case render(source, options) do
      {:ok, svg} -> svg
      {:error, error} -> raise error
    end
  end

  @doc """
  The diagram type `source` is written in, or `nil`.

  A type can be detected even when this build cannot render it yet.

      iex> Naiad.detect("graph TD\\n  A --> B")
      :flowchart
  """
  @spec detect(String.t()) :: diagram() | nil
  def detect(source) when is_binary(source) do
    case Naiad.Native.detect(source) do
      nil -> nil
      # A fixed set of ids, so the atom table stays bounded.
      type -> String.to_atom(type)
    end
  end

  @doc """
  The Mermaid release whose output naiad reproduces, such as `"13.0.0-alpha.1"`.
  """
  @spec upstream_mermaid_version() :: String.t()
  def upstream_mermaid_version, do: Naiad.Native.upstream_mermaid_version()

  defp normalize(options) when is_list(options) or is_map(options), do: options
end
