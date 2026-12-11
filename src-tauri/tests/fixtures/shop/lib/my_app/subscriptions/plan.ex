defmodule MyApp.Subscriptions.Plan do
  alias MyApp.Billing.Invoice

  def next_invoice(subscription) do
    %Invoice{customer_id: subscription.customer_id, total: subscription.price}
  end
end
