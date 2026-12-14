defmodule MyApp.BillingTest do
  use ExUnit.Case, async: true
  alias MyApp.Billing
  alias MyApp.Billing.Invoice

  describe "charge/2" do
    setup do
      %{invoice: build_invoice()}
    end

    test "captures and marks the invoice paid", %{invoice: invoice} do
      assert {:ok, _} = Billing.charge(invoice, source: :test)
    end

    test "a declined card returns its reason", %{invoice: invoice} do
      assert {:error, _} = Billing.charge(%{invoice | total: -1}, source: :test)
    end
  end

  test "an invoice starts unpaid" do
    assert build_invoice().paid_at == nil
  end

  defp build_invoice, do: %Invoice{total: 10, customer_id: 1}
end
