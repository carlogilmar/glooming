defmodule MyApp.Workers.RetryCharge do
  use Oban.Worker, queue: :billing, max_attempts: 5
  alias MyApp.{Billing, Repo}
  alias MyApp.Billing.Invoice

  @impl Oban.Worker
  def perform(%Oban.Job{args: %{"invoice_id" => id}}) do
    invoice = Repo.get!(Invoice, id)

    case Billing.charge(invoice, source: :retry) do
      {:ok, _} -> :ok
      {:error, reason} -> {:error, reason}
    end
  end
end
