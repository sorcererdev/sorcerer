defmodule Booking.Models do
  @moduledoc "A booking is a table held for the night."

  defstruct [:table]

  @doc "Says whether the booking holds the table."
  def for_table?(booking, table) do
    booking.table == table
  end

  def table_of(%__MODULE__{table: table}), do: table

  defp held?(booking) when is_map(booking) do
    booking.table != nil
  end

  defmacro held_table(booking), do: quote(do: unquote(booking).table)
end

defimpl String.Chars, for: Booking.Models do
  def to_string(booking), do: "table #{booking.table}"
end
