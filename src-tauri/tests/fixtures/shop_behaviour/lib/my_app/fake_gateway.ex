defmodule MyApp.FakeGateway do
  @behaviour MyApp.PaymentProvider

  @impl true
  def capture(_customer_id, cents), do: {:ok, %{amount: cents}}

  @impl true
  def refund(_customer_id, _cents), do: :ok
end
