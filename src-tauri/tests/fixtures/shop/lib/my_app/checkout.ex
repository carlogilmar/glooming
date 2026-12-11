defmodule MyApp.Checkout do
  alias MyApp.{Billing, Orders}

  def complete(order) do
    invoice = Orders.invoice_for(order)

    with {:ok, invoice} <- Billing.charge(invoice, source: :checkout) do
      Orders.mark_complete(order, invoice)
    end
  end
end
