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

  test "rejects invalid options" do
    assert {:error, %Naiad.Error{kind: :invalid_options, message: message}} =
             Naiad.render(@pets, pie: [legend_position: :nowhere])

    assert message =~ "invalid naiad options"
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

  test "returns errors for unsupported and unknown diagrams" do
    assert {:error, %Naiad.Error{kind: :unsupported_diagram, diagram: "state"}} =
             Naiad.render("stateDiagram-v2\n  [*] --> A")

    assert {:error, %Naiad.Error{kind: :unknown_diagram}} = Naiad.render("nope")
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
          assert File.exists?(@golden <> ".error.json")
          assert {:error, %Naiad.Error{}} = Naiad.render(source)
        end
      end
    end
  end
end
