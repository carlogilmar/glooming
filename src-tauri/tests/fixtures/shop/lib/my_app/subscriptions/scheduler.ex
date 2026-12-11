defmodule MyApp.Subscriptions.Scheduler do
  alias MyApp.Repo
  alias MyApp.Subscriptions.Renewal

  def renew_due(now) do
    Repo.all(due_query(now))
    |> Enum.each(fn subscription -> Renewal.renew(subscription) end)
  end

  defp due_query(now), do: Ecto.Query.where(MyApp.Subscriptions.Subscription, [s], s.renews_at <= ^now)
end
