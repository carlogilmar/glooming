defmodule MyApp.Subscriptions.Renewal do
  alias MyApp.Billing
  alias MyApp.Subscriptions.Plan

  def renew(subscription) do
    subscription
    |> Plan.next_invoice()
    |> Billing.charge(source: :renewal)
  end
end
