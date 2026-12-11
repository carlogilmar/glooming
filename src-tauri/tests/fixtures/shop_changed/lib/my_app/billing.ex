defmodule MyApp.Billing do
  @moduledoc "Takes money. Every charge in the app goes through here."
  alias MyApp.{Repo, Gateway}
  alias MyApp.Billing.Invoice

  def charge(%Invoice{} = invoice, opts) do
    amount = to_cents(invoice.total)

    case Gateway.capture(invoice.customer_id, amount) do
      {:ok, receipt} -> mark_paid(invoice, receipt)
      {:error, reason} -> {:error, explain(reason)}
    end
  end

  def mark_paid(invoice, receipt) do
    invoice
    |> Invoice.paid_changeset(receipt)
    |> Repo.update()
  end

  def explain(:card_declined), do: "Your card was declined."
  def explain(_), do: "The payment could not be completed."

  def fetch_invoice!(id), do: Repo.get!(Invoice, id)

  defp to_cents(total), do: round(total * 100)
end
