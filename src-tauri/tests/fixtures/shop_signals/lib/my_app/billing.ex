defmodule MyApp.Billing do
  @moduledoc "Takes money. Every charge in the app goes through here."
  require Logger
  alias MyApp.{Repo, Gateway}
  alias MyApp.Billing.Invoice

  def charge(%Invoice{} = invoice, opts) do
    amount = to_cents(invoice.total)
    :telemetry.execute([:my_app, :billing, :charge], %{count: 1}, %{source: opts[:source]})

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

  def explain(reason) do
    Logger.error("charge failed: #{inspect(reason)}")
    "The payment could not be completed."
  end

  defp to_cents(total), do: round(total * 100)
end
