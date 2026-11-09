defmodule Naiad.Error do
  @moduledoc """
  Why a render failed.

    * `:kind` is `:parse`, `:unknown_diagram`, `:unsupported_diagram`,
      `:unsupported_format` (the diagram has no text form, from `Naiad.render_ascii/2`),
      `:invalid_options` or `:internal` (the diagram cannot be drawn for a reason outside the source, such as
      options that move a coordinate to infinity; upstream's `INTERNAL`).
    * `:diagnostics` lists every error and warning for `:parse`, each a map with `:code`
      (upstream's stable code, such as `"PIE_NEGATIVE_VALUE"`), `:message`, `:severity`
      (`:error` or `:warning`) and `:range`, a `{start, end}` tuple of UTF-8 byte offsets
      into the source, end exclusive.
    * `:diagram` is the detected diagram type for `:unsupported_diagram` and
      `:unsupported_format`.
    * `:format` is the output format asked for (`"ascii"`) for `:unsupported_format`.
  """

  @type diagnostic :: %{
          code: String.t(),
          message: String.t(),
          severity: :error | :warning,
          range: {non_neg_integer(), non_neg_integer()}
        }

  @type t :: %__MODULE__{
          kind:
            :parse
            | :unknown_diagram
            | :unsupported_diagram
            | :unsupported_format
            | :invalid_options
            | :internal,
          message: String.t(),
          diagnostics: [diagnostic()],
          diagram: String.t() | nil,
          format: String.t() | nil
        }

  defexception [:kind, :message, diagnostics: [], diagram: nil, format: nil]

  @doc false
  def from_native(%{} = map), do: struct!(__MODULE__, map)
end
