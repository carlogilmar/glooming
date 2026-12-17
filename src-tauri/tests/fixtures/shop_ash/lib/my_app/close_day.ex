defmodule MyApp.CloseDay do
  def run(amount), do: MyApp.Ledger.settle!(amount, actor: :system)
end
