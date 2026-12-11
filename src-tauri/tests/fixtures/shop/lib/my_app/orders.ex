defmodule MyApp.Orders do
  alias MyApp.Repo
  alias MyApp.Billing.Invoice

  def invoice_for(order), do: Repo.get_by!(Invoice, order_id: order.id)

  def mark_complete(order, invoice) do
    order
    |> Ecto.Changeset.change(status: :complete, invoice_id: invoice.id)
    |> Repo.update()
  end
end
