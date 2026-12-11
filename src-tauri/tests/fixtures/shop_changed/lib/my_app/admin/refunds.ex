defmodule MyApp.Admin.Refunds do
  alias MyApp.Billing

  @doc "Charges an invoice again after a refund was reversed."
  def recharge(invoice) do
    Billing.charge(invoice, source: :admin)
  end
end
