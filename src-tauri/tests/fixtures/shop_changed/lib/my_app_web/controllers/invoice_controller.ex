defmodule MyAppWeb.InvoiceController do
  use MyAppWeb, :controller
  alias MyApp.Billing


  def pay(conn, %{"id" => id}) do
    invoice = Billing.fetch_invoice!(id)

    case Billing.charge(invoice, source: :web) do
      {:ok, _} -> redirect(conn, to: ~p"/invoices/#{id}")
      {:error, msg} -> conn |> put_flash(:error, msg) |> render(:show)
    end
  end
end
