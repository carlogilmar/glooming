defmodule MyApp.Workers.SendReceipt do
  use Oban.Worker, queue: :mailers
  alias MyApp.Mailer

  @impl Oban.Worker
  def perform(%Oban.Job{args: %{"email" => email}}) do
    Mailer.deliver_receipt(email)
  end
end
