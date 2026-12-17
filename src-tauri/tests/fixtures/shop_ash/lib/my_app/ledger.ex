defmodule MyApp.Ledger do
  use Ash.Domain

  resources do
    resource MyApp.Ledger.Journal do
      define :settle, action: :post, args: [:amount]
    end
  end
end
