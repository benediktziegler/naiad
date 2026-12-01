defmodule NaiadTest do
  use ExUnit.Case, async: true
  doctest Naiad

  @conformance Path.expand("../../../conformance", __DIR__)
  @pets ~s(pie title Pets\n  "Dogs" : 386\n  "Cats" : 85\n  "Rats" : 15)
  # The render id shows up in the ids of the accessibility elements.
  @accessible ~s(pie\n  accTitle: Pets\n  "Dogs" : 386\n  "Cats" : 85)

  test "renders SVG" do
    assert {:ok, "<svg" <> _} = Naiad.render(@pets)
    assert Naiad.render!(@accessible) =~ ~s(id="naiad-title")
  end

  test "applies options given as keywords or maps, snake_case or camelCase" do
    assert Naiad.render!(@accessible, id: "chart") =~ ~s(id="chart-title")
    default = Naiad.render!(@pets)
    bottom = Naiad.render!(@pets, pie: [legend_position: :bottom])
    assert bottom != default
    assert Naiad.render!(@pets, %{"pie" => %{"legendPosition" => "bottom"}}) == bottom
    assert Naiad.render!(@pets, %{pie: %{legendPosition: "bottom"}}) == bottom
  end

  test "applies themes" do
    svg = Naiad.render!(@pets, theme: "dark", theme_variables: [pie1: "#123456"])
    assert svg =~ "--mermaid-pie1,#123456"

    assert {:ok, _, [%{code: "THEME_UNAVAILABLE"}]} =
             Naiad.render_with_warnings(@pets, theme: "nope")
  end

  test "rejects invalid options" do
    assert {:error, %Naiad.Error{kind: :invalid_options, message: message}} =
             Naiad.render(@pets, pie: "top")

    assert message =~ "invalid naiad options"
  end

  test "returns warnings" do
    source = ~s|flowchart TD\n  A --> B\n  click A "javascript:alert(1)"|

    assert {:ok, "<svg" <> _, warnings} = Naiad.render_with_warnings(source, flowchrt: [])

    assert Enum.map(warnings, & &1.code) == ["OPTION_UNKNOWN", "URL_REFUSED"]
    assert Enum.all?(warnings, &(&1.severity == :warning))
    assert {:ok, _, []} = Naiad.render_with_warnings(@pets)
  end

  test "takes limits, nil for none" do
    big = @pets <> "\n%% " <> String.duplicate("x", 50_000) <> "\n"

    assert {:error, %Naiad.Error{kind: :parse, diagnostics: [%{code: "SOURCE_LIMIT"} | _]}} =
             Naiad.render(big)

    assert {:ok, _} = Naiad.render(big, limits: [max_source_length: nil])
    assert {:error, %Naiad.Error{kind: :parse}} = Naiad.render(@pets, max_text_size: 10)

    assert {:error, %Naiad.Error{kind: :invalid_options}} =
             Naiad.render(@pets, limits: [max_edges: -1])
  end

  test "takes icon_packs, their Iconify JSON as written" do
    src = ~s(flowchart LR\n  a["fa:fa-my_car Car"])

    packs = [
      %{
        name: "fa",
        icons: %{"icons" => %{"my_car" => %{"body" => ~s(<path d="M0 0h16v16H0z"/>)}}}
      }
    ]

    assert {:ok, svg} = Naiad.render(src)
    refute svg =~ "M0 0h16v16H0z"
    assert {:ok, svg} = Naiad.render(src, icon_packs: packs)
    assert svg =~ "M0 0h16v16H0z"

    assert {:ok, _, [%{code: "ICON_NOT_RENDERED"}]} =
             Naiad.render_with_warnings(~s(flowchart LR\n  a["fab:fa-x"]), icon_packs: packs)

    assert {:error, %Naiad.Error{kind: :invalid_options}} =
             Naiad.render(src, icon_packs: [%{name: "fa"}])
  end

  test "takes security_level and link_schemes" do
    src = ~s(flowchart LR\n  A --> B\n  click A "ftp://example.com/a")
    assert {:ok, svg} = Naiad.render(src)
    refute svg =~ "ftp://"
    assert {:ok, svg} = Naiad.render(src, link_schemes: ["ftp"])
    assert svg =~ "ftp://example.com/a"

    assert {:ok, _, [%{code: "SECURITY_LEVEL"}, %{code: "URL_REFUSED"}]} =
             Naiad.render_with_warnings(src, security_level: "sandbox")
  end

  test "rejects options nested too deep" do
    deep = Enum.reduce(1..100, %{}, fn _, acc -> %{a: acc} end)

    assert {:error, %Naiad.Error{kind: :invalid_options, message: message}} =
             Naiad.render(@pets, pie: deep)

    assert message =~ "deeper"
  end

  test "returns parse errors with diagnostics" do
    assert {:error, %Naiad.Error{kind: :parse, diagnostics: [diagnostic | _]} = error} =
             Naiad.render(~s(pie\n"a" : -1))

    assert %{code: "PIE_NEGATIVE_VALUE", severity: :error, range: {start, stop}} = diagnostic
    assert start < stop
    assert Exception.message(error) == diagnostic.message
    assert_raise Naiad.Error, fn -> Naiad.render!(~s(pie\n"a" : -1)) end
  end

  test "returns internal errors for options that cannot be drawn" do
    assert {:error, %Naiad.Error{kind: :internal, message: message}} =
             Naiad.render(@pets, pie: [text_position: 1.0e308])

    assert message =~ "Infinity"
  end

  test "returns errors for unknown diagrams and renders experimental ones" do
    # The package ships every diagram type, the experimental ones included, so no type is
    # unsupported: an event model renders, or fails to parse as in Mermaid 12.
    assert {:ok, "<svg" <> _} = Naiad.render("eventmodeling\n  tf 01 ui Cart")

    assert {:error, %Naiad.Error{kind: :parse}} = Naiad.render("eventmodeling\n  title T")

    assert {:error, %Naiad.Error{kind: :unknown_diagram}} = Naiad.render("nope")
  end

  test "draws diagrams as text" do
    source = "flowchart LR\n  A --> B"
    assert {:ok, "┌───┐" <> _} = Naiad.render_ascii(source)
    assert {:ok, "+---+" <> _} = Naiad.render_ascii(source, ascii: [charset: :ascii])

    assert {:ok, _, [%{code: "ASCII_TOO_WIDE", severity: :warning}]} =
             Naiad.render_ascii_with_warnings(source, ascii: [max_width: 3])

    assert {:error, %Naiad.Error{kind: :unsupported_format, diagram: "pie", format: "ascii"}} =
             Naiad.render_ascii(@pets)

    assert {:error, %Naiad.Error{kind: :parse}} = Naiad.render_ascii("flowchart LR\n  A -->")
  end

  test "renders flat SVG" do
    assert {:ok, svg} = Naiad.render(@pets, flat: true, theme: "dark")
    assert String.starts_with?(svg, "<svg") and not String.contains?(svg, "var(")
    assert {:ok, ^svg} = Naiad.render(@pets, %{"flat" => true, "theme" => "dark"})
    assert {:ok, plain} = Naiad.render(@pets)
    assert String.contains?(plain, "var(")

    assert {:ok, _, [%{code: "OPTION_UNKNOWN"}]} =
             Naiad.render_with_warnings(@pets, flat: true, nope: 1)
  end

  test "draws diagrams as images" do
    assert {:ok, <<0x89, "PNG", _::binary>>} = Naiad.render_image(@pets)

    assert {:ok, <<0xFF, 0xD8, 0xFF, _::binary>>, [%{code: "RASTER_OPTION"}]} =
             Naiad.render_image_with_warnings(@pets, :jpeg, raster: [quality: 0, scale: 2])

    assert {:ok, <<0x89, "PNG", _::binary>>} =
             Naiad.render_image(@pets, :png, %{"raster" => %{"background" => "transparent"}})

    assert {:ok, <<0xFF, 0xD8, _::binary>>} =
             Naiad.render_image(@pets, :jpg, fonts: ["not a font"], raster: [width: 100])

    assert {:error, %Naiad.Error{kind: :unknown_diagram}} = Naiad.render_image("nope")
    assert {:error, %Naiad.Error{kind: :invalid_options}} = Naiad.render_image(@pets, :gif)
  end

  test "detects diagram types" do
    assert Naiad.detect(@pets) == :pie
    assert Naiad.detect("nope") == nil
    assert Naiad.detect("gantt\n  title x") == :gantt
    assert Naiad.detect("quadrantChart") == :quadrantChart
  end

  test "reports the upstream version" do
    pinned = @conformance |> Path.join("UPSTREAM_VERSION") |> File.read!() |> String.trim()
    assert Naiad.upstream_mermaid_version() == pinned
  end

  test "renders concurrently" do
    results =
      1..16
      |> Task.async_stream(fn _ -> Naiad.render!(@pets) end)
      |> Enum.map(fn {:ok, svg} -> svg end)

    assert results |> Enum.uniq() |> length() == 1
  end

  describe "conformance corpus" do
    for path <- @conformance |> Path.join("corpus/*/*.mmd") |> Path.wildcard() |> Enum.sort() do
      diagram = path |> Path.dirname() |> Path.basename()
      name = Path.basename(path, ".mmd")
      @path path
      @golden Path.join([@conformance, "golden", diagram, name])

      test "#{diagram}/#{name}" do
        source = File.read!(@path)

        if File.exists?(@golden <> ".svg") do
          expected = (@golden <> ".svg") |> File.read!() |> String.trim_trailing("\n")
          assert Naiad.render(source) == {:ok, expected}
        else
          error = File.read!(@golden <> ".error.json")

          case Naiad.render_with_warnings(source) do
            {:error, %Naiad.Error{}} ->
              :ok

            # Mermaid 13 has no renderer for an experimental type this package draws.
            {:ok, _svg, warnings} ->
              assert error =~ ~r/"code":\s*"UNSUPPORTED_DIAGRAM"/
              assert "EXPERIMENTAL_DIAGRAM" in Enum.map(warnings, & &1.code)
          end
        end

        if File.exists?(@golden <> ".txt") do
          expected = (@golden <> ".txt") |> File.read!() |> String.trim_trailing("\n")
          assert Naiad.render_ascii(source) == {:ok, expected}
        end
      end
    end
  end
end
