defmodule MyApp.PaymentProvider do
  @moduledoc "What a card processor must do."

  @callback capture(customer_id :: term, cents :: integer) :: {:ok, map} | {:error, atom}
  @callback refund(customer_id :: term, cents :: integer) :: :ok | {:error, atom}
end
