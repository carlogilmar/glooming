defmodule MyAppWeb.CheckoutController do
  use MyAppWeb, :controller
  alias MyApp.Checkout

  def create(conn, _params) do
    case Checkout.complete(conn.assigns.order) do
      {:ok, order} -> redirect(conn, to: ~p"/orders/#{order.id}")
      {:error, msg} -> conn |> put_flash(:error, msg) |> render(:new)
    end
  end
end
