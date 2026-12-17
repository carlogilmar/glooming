defmodule MyApp.Ledger.Journal do
  use Ash.Resource, domain: MyApp.Ledger
  alias MyApp.Ledger.Settle

  actions do
    create :post do
      change {Settle, kind: :cash}
      change fn changeset, _ -> MyApp.Billing.charge(changeset, 1) end
    end
  end

  relationships do
    belongs_to :order, MyApp.Orders
  end
end
