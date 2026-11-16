# Times naiad's Elixir binding (bindings/elixir, `Naiad.render/2`) on the inputs of a manifest.
#
#   cd bindings/elixir && MIX_ENV=prod NAIAD_BUILD=1 mix run ../../bench/elixir.exs \
#     ../../bench/out/cases.json ../../bench/out/naiad-elixir.json
#
# MIX_ENV=prod builds the NIF in release mode. The same loop as bench/rust/src/main.rs and
# timing.mjs: one render to check the input and warm up, then renders until BENCH_TIME_MS
# (default 300) has passed and at least BENCH_MIN_ITERS (default 5) were timed (3 when one
# render takes longer than the budget); the result is the median in nanoseconds.
[manifest, out] = System.argv()
budget = String.to_integer(System.get_env("BENCH_TIME_MS", "300")) * 1_000_000
min_iters = String.to_integer(System.get_env("BENCH_MIN_ITERS", "5"))
now = fn -> System.monotonic_time(:nanosecond) end

measure = fn src, options ->
  first = now.()

  case Naiad.render(src, options) do
    {:error, error} ->
      %{ok: false, error: error |> Exception.message() |> String.split("\n") |> hd()}

    {:ok, svg} ->
      min_iters = if now.() - first >= budget, do: min(min_iters, 3), else: min_iters
      start = now.()

      samples =
        Stream.repeatedly(fn ->
          t = now.()
          Naiad.render(src, options)
          now.() - t
        end)
        |> Enum.reduce_while([], fn sample, acc ->
          acc = [sample | acc]
          n = length(acc)
          done = (n >= min_iters and now.() - start >= budget) or n >= 100_000
          if done, do: {:halt, acc}, else: {:cont, acc}
        end)
        |> Enum.sort()

      %{
        ok: true,
        median_ns: Enum.at(samples, div(length(samples), 2)) * 1.0,
        iterations: length(samples),
        svg_bytes: byte_size(svg)
      }
  end
end

results =
  manifest
  |> File.read!()
  |> JSON.decode!()
  |> Enum.map(fn %{"id" => id, "path" => path} = c ->
    options = if c["limits"], do: %{"limits" => c["limits"]}, else: []
    result = measure.(File.read!(path), options)
    IO.puts(:stderr, "naiad-elixir #{id}: #{JSON.encode!(result)}")
    {id, result}
  end)
  |> Map.new()

version = Mix.Project.config()[:version]

File.write!(
  out,
  JSON.encode!(%{engine: "naiad-elixir", version: version, results: results}) <> "\n"
)
