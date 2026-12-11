defmodule MyApp.Mailer do
  use Swoosh.Mailer, otp_app: :my_app

  def deliver_receipt(email) do
    email |> receipt() |> deliver()
  end

  defp receipt(email), do: Swoosh.Email.new(to: email, subject: "Your receipt")
end
