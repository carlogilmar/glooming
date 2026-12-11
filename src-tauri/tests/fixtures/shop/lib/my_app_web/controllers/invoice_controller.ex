defmodule MyAppWeb.InvoiceController do
  use MyAppWeb, :controller
  alias MyApp.{Billing, Repo}
  alias MyApp.Billing.Invoice

  def pay(conn, %{"id" => id}) do
    invoice = Repo.get!(Invoice, id)

    case Billing.charge(invoice, source: :web) do
      {:ok, _} -> redirect(conn, to: ~p"/invoices/#{id}")
      {:error, msg} -> conn |> put_flash(:error, msg) |> render(:show)
    end
  end
end
