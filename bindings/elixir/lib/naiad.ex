defmodule Naiad do
  @moduledoc """
  Render [Mermaid](https://mermaid.js.org) v13 diagrams to SVG, text, PNG or JPEG, without a
  browser.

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

  The `state` section also takes `use_max_width`, `min_node_width`, `rank_spacing` and
  `title_top_margin`; builds with the experimental `requirement` feature read requirement
  diagrams' `use_max_width`, `node_spacing`, `rank_spacing` and `title_top_margin` from it,
  as Mermaid 12 does. The
  `er` section takes `use_max_width`, `diagram_padding`, `min_entity_width`,
  `entity_padding`, `node_spacing` and `rank_spacing`. The `journey` section takes
  `use_max_width`, `diagram_margin_x`, `diagram_margin_y`, `left_margin`, `max_label_width`,
  `width`, `height`, `task_margin`, `box_text_margin`, `task_font_family`, `task_font_size`,
  `title_font_family`, `title_font_size`, `title_color`, `section_colours` and
  `actor_colours`. The `timeline` section takes `use_max_width`, `left_margin`, `padding`
  and `disable_multicolor`. The `quadrant_chart` section takes `use_max_width`, `chart_width`, `chart_height`, `title_font_size`, `title_padding`, `quadrant_padding`, `x_axis_label_padding`, `y_axis_label_padding`, `x_axis_label_font_size`, `y_axis_label_font_size`, `quadrant_label_font_size`, `quadrant_text_top_padding`, `point_text_padding`, `point_label_font_size`, `point_radius`, `x_axis_position`, `y_axis_position`, `quadrant_internal_border_stroke_width` and `quadrant_external_border_stroke_width`. The `packet` section takes `use_max_width`, `row_height`, `bit_width`, `bits_per_row`, `show_bits`, `bit_order`, `padding_x` and `padding_y`. The `sankey` section takes `use_max_width`, `width`, `height`, `link_color`, `node_alignment`, `show_values`, `prefix`, `suffix`, `node_width`, `node_padding`, `label_style` and `node_colors` (whose keys, node names, are camelCased like every other key, so a name with `_` in it cannot be coloured from Elixir). The `gantt` section takes `use_max_width`, `use_width` (the chart's width, 1200), `title_top_margin`, `bar_height`, `bar_gap`, `top_padding`, `right_padding`, `left_padding`, `grid_line_start_padding`, `font_size`, `section_font_size`, `number_section_styles`, `axis_format`, `tick_interval`, `top_axis`, `display_mode` and `weekday` (and v12's `theme`, which beats the root `theme`); charts are scheduled at 2000-01-01T00:00:00Z, in UTC. The `git_graph` section takes `use_max_width`, `title_top_margin`, `diagram_padding`, `main_branch_name`, `main_branch_order`, `show_branches`, `show_commit_label`, `rotate_commit_label` and `parallel_commits`. The `xy_chart` section takes `use_max_width`, `width`, `height`, `title_font_size`, `title_padding`, `show_data_label`, `show_data_label_outside_bar`, `show_title`, `show_legend`, `legend_font_size`, `legend_padding`, `chart_orientation`, `plot_reserved_space_percent`, `x_axis` and `y_axis`; `radar` takes `use_max_width`, `width`, `height`, `margin_top`, `margin_right`, `margin_bottom`, `margin_left`, `axis_scale_factor`, `axis_label_factor` and `curve_tension`; `treemap` takes `use_max_width`, `padding`, `diagram_padding`, `show_values`, `node_width`, `node_height` and `value_format` (a d3-format specifier); like Mermaid it accepts `border_width`, `value_font_size` and `label_font_size` but does not use them. The `c4` section, read only by builds with the experimental `c4` feature, takes Mermaid 12's keys such as `c4_shape_margin`, `c4_shape_padding`, `width`, `wrap` and `person_font_size` (the element colours, `person_bg_color` and the like, keep their `_` in Mermaid, so Elixir cannot set them). The `architecture` section, read only by builds with the experimental `architecture` feature, takes Mermaid 12's keys `use_max_width`, `padding`, `icon_size`, `font_size`, `randomize` (naiad lays out from a fixed start and warns), `node_separation`, `ideal_edge_length_multiplier`, `edge_elasticity`, `num_iter` and `seed`. The `block` section, read only by builds with the experimental `block` feature, takes Mermaid 12's keys `use_max_width` and `padding`. The `kanban` section takes `use_max_width`, `padding`, `section_width` and `ticket_base_url`. The `mindmap` section takes `use_max_width`, `padding`, `max_node_width`, `color_by` (`"branch"` or `"depth"`) and `layout_algorithm` (Mermaid 12's, unused: the root `layout` picks the engine). The `cynefin` section takes `use_max_width`, `width`, `height`, `padding`, `show_domain_descriptions`, `boundary_amplitude` and `seed`. The `ishikawa` section, read only by builds with the experimental `ishikawa` feature, takes Mermaid 12's keys `use_max_width` and `diagram_padding`. The `venn` section takes `use_max_width`, `width`, `height`, `padding` and `use_debug_layout` (and v12's `theme`, which beats the root `theme`). The `"wardley-beta"` section (a string key, written as Mermaid writes it) takes `use_max_width`, `width`, `height`, `padding`, `node_radius`, `node_label_offset`, `axis_font_size`, `label_font_size`, `show_grid` and `theme` (which beats the root `theme`). The `railroad` section, read by every railroad dialect (`railroad-beta`, `railroad-ebnf-beta`, `railroad-abnf-beta`, `railroad-peg-beta`) in builds with the experimental `railroad` feature, takes Mermaid 12's keys `use_max_width`, `padding`, `vertical_separation`, `horizontal_separation`, `arc_radius`, `stroke_width`, `marker_radius`, `font_size`, `font_family` and the colours `terminal_fill`, `terminal_stroke`, `terminal_text_color`, `non_terminal_fill`, `non_terminal_stroke`, `non_terminal_text_color`, `line_color`, `marker_fill`, `special_fill`, `special_stroke` and `rule_name_color`. The `usecase` section, read only by builds with the experimental `usecase` feature, takes Mermaid 12's keys `use_max_width`, `wrapping_width`, `min_node_width`, `actor_font_size`, `actor_font_weight`, `usecase_font_size`, `usecase_font_weight`, `node_spacing`, `rank_spacing`, `diagram_padding` and `color_scheme` (`"role"` or `"rotate"`). The `swimlane` section, read only by builds with the experimental `swimlane` feature, takes Mermaid 12's keys `line_hops` (`"arc"`, `"gap"` or `false`), `ignore_cross_lane_edges`, `optimize_ranks_by_crossings` and `automatic_lane_ordering`; swimlane diagrams also read the `flowchart` section as Mermaid 12 does, including `title_top_margin`, `step_numbers` and `step_duration`. The `agentflow` section, read only by builds with the experimental `agentflow` feature, takes Mermaid 12's keys `node_spacing`, `rank_spacing`, `wrapping_width`, `min_node_width`, `diagram_padding`, `title_top_margin` and `use_max_width`; agentflow diagrams also read `padding`, `curve` and `inherit_dir` from the `flowchart` section. The `eventmodeling` section, read only by builds with the experimental `eventmodeling` feature, takes Mermaid 12's keys `use_max_width`, `padding` and `row_height`. The `tree_view` section, read only by builds with the experimental `treeview` feature, takes Mermaid 12's keys `use_max_width`, `row_indent`, `padding_x`, `padding_y`, `line_thickness`, `show_icons`, `default_icon_pack`, `filename_icons` and `extension_icons`.

  `:ascii` sets the text output of `render_ascii/2`: `charset` (`"unicode"` box drawing, the
  default, or `"ascii"`), `padding` (`"compact"` or `"roomy"`) and `max_width` (a width in
  cells; a wider drawing warns with `"ASCII_TOO_WIDE"`).

  `:raster` sets the images of `render_image/3`: `scale` (pixels per SVG unit, default 1),
  `width` (pixels, wins over `scale`), `background` (a CSS colour, default `"white"`;
  `"transparent"` for a see-through PNG) and `quality` (JPEG, 1 to 100, default 90).

  `:id` is the render id, the prefix of element ids inside the SVG (default `"naiad"`).
  `:font_size` is Mermaid's root `fontSize` (default 16); only timelines read it, for their
  box heights. `:theme` picks one of Mermaid's themes (`"redux-color"` by default,
  `"default"`, `"dark"`, `"forest"`, `"neutral"`, `"base"`, `"neo"`, `"auto"`, …),
  `:theme_variables` overrides its values (`[primary_color: "#ffd6a5"]`), and `:font_family`
  sets the theme's font unless `:theme_variables` does. `:layout` names the layout of
  flowcharts, class, state and ER diagrams and mindmaps (`"layered"`, alias `"dagre"`, is
  built in, and mindmaps' default `"tree"`; others warn and use the diagram's default), `wrap: true` wraps sequence diagram labels, and
  `line_hops: true` (or `"arc"`, `"gap"`) makes crossing edge lines hop over each other. Config in the
  source (front matter `config` and `%%{init}%%` directives) is merged over the options, as
  Mermaid merges it.

  naiad is a port of Mermaid, Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See
  THIRD_PARTY_NOTICES for Mermaid and the projects it builds on.
  """

  @typedoc """
  A diagram type: one Mermaid v13 renders, or another type upstream detects (`:c4`,
  `:block`, …), which fails to render with `:unsupported_diagram`.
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
  Draws a diagram as text, as Mermaid's `renderAscii`: box-drawing characters by default,
  plain ASCII with `ascii: [charset: "ascii"]`.

  Flowcharts, sequence diagrams, ER, info, packet and kanban diagrams have a text form; other types fail with `:unsupported_format`.

      iex> Naiad.render_ascii("graph LR\\n  A --> B")
      {:ok, "┌───┐      ┌───┐\\n│ A ├─────►│ B │\\n└───┘      └───┘"}
  """
  @spec render_ascii(String.t(), keyword() | map()) ::
          {:ok, String.t()} | {:error, Naiad.Error.t()}
  def render_ascii(source, options \\ []) when is_binary(source) do
    case render_ascii_with_warnings(source, options) do
      {:ok, text, _warnings} -> {:ok, text}
      {:error, error} -> {:error, error}
    end
  end

  @doc """
  Like `render_ascii/2`, but also returns the warnings: features text has no form for
  (`"ASCII_DROPPED"`), shapes drawn as plain boxes (`"ASCII_SHAPE"`), edges without a free
  lane (`"ASCII_ROUTE"`), a drawing wider than `max_width` (`"ASCII_TOO_WIDE"`), and those of
  `render_with_warnings/2`.
  """
  @spec render_ascii_with_warnings(String.t(), keyword() | map()) ::
          {:ok, String.t(), [Naiad.Error.diagnostic()]} | {:error, Naiad.Error.t()}
  def render_ascii_with_warnings(source, options \\ []) when is_binary(source) do
    case Naiad.Native.render_ascii(source, normalize(options)) do
      {:ok, text, _columns, _rows, warnings} -> {:ok, text, warnings}
      {:error, error} -> {:error, Naiad.Error.from_native(error)}
    end
  end

  @doc """
  Draws a diagram as a PNG or JPEG image (naiad's own output; Mermaid draws SVG only).
  `format` is `:png` (default) or `:jpeg` (also `:jpg`); any other is an `:invalid_options`
  error.

  The `:raster` options set the scale, width, background and quality. Text is drawn with the
  built-in Liberation Sans, which has Arial's metrics; the `:fonts` option adds font files
  (binaries of TrueType or OpenType files) for other families. `theme: "auto"` draws the
  light colours, and images in the diagram are not fetched.

      iex> {:ok, png} = Naiad.render_image("graph LR\\n  A --> B", :png, raster: [scale: 2])
      iex> binary_part(png, 1, 3)
      "PNG"
  """
  @spec render_image(String.t(), :png | :jpeg | :jpg, keyword() | map()) ::
          {:ok, binary()} | {:error, Naiad.Error.t()}
  def render_image(source, format \\ :png, options \\ []) when is_binary(source) do
    case render_image_with_warnings(source, format, options) do
      {:ok, image, _warnings} -> {:ok, image}
      {:error, error} -> {:error, error}
    end
  end

  @doc """
  Like `render_image/3`, but also returns the warnings: those of `render_with_warnings/2`,
  a `:raster` option that does not read (`"RASTER_OPTION"`), images left out
  (`"RASTER_IMAGE_SKIPPED"`) and an image scaled down to fit (`"RASTER_TOO_LARGE"`).
  """
  @spec render_image_with_warnings(String.t(), :png | :jpeg | :jpg, keyword() | map()) ::
          {:ok, binary(), [Naiad.Error.diagnostic()]} | {:error, Naiad.Error.t()}
  def render_image_with_warnings(source, format \\ :png, options \\ [])
      when is_binary(source) and is_atom(format) do
    {fonts, options} = pop_fonts(normalize(options))

    case Naiad.Native.render_image(source, Atom.to_string(format), options, fonts) do
      {:ok, image, _width, _height, warnings} -> {:ok, image, warnings}
      {:error, error} -> {:error, Naiad.Error.from_native(error)}
    end
  end

  defp pop_fonts(options) when is_map(options) do
    {fonts, rest} = Map.pop(options, :fonts, [])
    {fonts, rest} = if fonts == [], do: Map.pop(rest, "fonts", []), else: {fonts, rest}
    {List.wrap(fonts), rest}
  end

  defp pop_fonts(options) when is_list(options) do
    {fonts, rest} = Keyword.pop(options, :fonts, [])
    {List.wrap(fonts), rest}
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
  The Mermaid release whose output naiad reproduces, such as `"13.0.0-alpha.3"`.
  """
  @spec upstream_mermaid_version() :: String.t()
  def upstream_mermaid_version, do: Naiad.Native.upstream_mermaid_version()

  defp normalize(options) when is_list(options) or is_map(options), do: options
end
