defmodule MyApp.Subscriptions.Scheduler do
  require Logger
  alias MyApp.Repo
  alias MyApp.Subscriptions.Renewal

  def renew_due(now) do
    subscriptions = Repo.all(due_query(now))
    Logger.info("renewing #{length(subscriptions)} subscriptions")
    MyApp.Metrics.renewals(length(subscriptions))
    _ids = MapSet.new(subscriptions, & &1.id)
    Enum.each(subscriptions, fn subscription -> Renewal.renew(subscription) end)
  end

  defp due_query(now), do: Ecto.Query.where(MyApp.Subscriptions.Subscription, [s], s.renews_at <= ^now)
end
