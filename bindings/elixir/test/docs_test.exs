defmodule Naiad.DocsTest do
  use ExUnit.Case, async: true

  @processor Mix.Project.config()[:docs][:markdown_processor]

  defp to_html(markdown) do
    markdown
    |> ExDoc.Markdown.to_ast(markdown_processor: @processor)
    |> ExDoc.DocAST.to_html()
    |> IO.iodata_to_binary()
  end

  test "the README's GitHub alerts become ExDoc callouts" do
    html = to_html(File.read!("README.md"))

    assert html =~ ~s(class="admonition warning")
    refute html =~ "[!"
  end

  test "every GitHub alert has a callout class" do
    for {kind, class} <- [
          {"NOTE", "info"},
          {"TIP", "tip"},
          {"IMPORTANT", "info"},
          {"WARNING", "warning"},
          {"CAUTION", "error"}
        ] do
      html = to_html("> [!#{kind}]\n> Body.\n")
      assert html =~ ~s(class="admonition #{class}")
      assert html =~ "Body."
    end
  end
end
