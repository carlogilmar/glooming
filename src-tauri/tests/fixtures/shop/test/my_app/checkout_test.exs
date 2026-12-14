defmodule MyApp.CheckoutTest do
  use ExUnit.Case
  alias MyApp.Checkout

  test "completes an order" do
    assert {:ok, _} = Checkout.complete(%{id: 1})
  end
end
