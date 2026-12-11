defmodule MyApp.Billing.Invoice do
  use Ecto.Schema
  import Ecto.Changeset

  schema "invoices" do
    field :total, :decimal
    field :customer_id, :id
    field :paid_at, :utc_datetime
  end

  def paid_changeset(invoice, receipt) do
    change(invoice, paid_at: receipt.captured_at)
  end
end
