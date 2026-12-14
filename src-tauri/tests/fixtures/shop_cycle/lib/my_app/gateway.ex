defmodule MyApp.Gateway do
  @moduledoc "The card processor's client."
  @behaviour MyApp.PaymentProvider

  @impl true
  def capture(customer_id, cents) do
    Req.post("/captures", json: %{customer: customer_id, amount: cents})
    |> decode()
  end

  defp decode({:ok, %{status: 200, body: body}}), do: {:ok, body}
  defp decode({:ok, %{body: %{"code" => code}}}), do: {:error, MyApp.Billing.explain(String.to_atom(code))}
  defp decode({:error, _} = err), do: err
end
