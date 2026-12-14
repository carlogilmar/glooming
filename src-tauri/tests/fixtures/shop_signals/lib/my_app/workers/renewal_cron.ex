defmodule MyApp.Workers.RenewalCron do
  use Oban.Worker, queue: :billing
  alias MyApp.Subscriptions.Scheduler

  @impl Oban.Worker
  def perform(_job) do
    OpenTelemetry.Tracer.with_span "subscriptions.renew" do
      Scheduler.renew_due(DateTime.utc_now())
    end
  end
end
