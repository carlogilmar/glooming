defmodule MyApp.Metrics do
  @moduledoc "Every metric the app sends, by name — the one place :telemetry is called for them."

  def renewals(count), do: emit(:renewals, %{count: count})

  defp emit(event, measurements), do: :telemetry.execute([:my_app, event], measurements, %{})
end
