defmodule Booking.CloseTableTest do
  use ExUnit.Case

  test "close_table keeps the other tables" do
    kept = Booking.CloseTable.close_table([%Booking.Models{table: 1}], 2)
    assert hd(kept).table == 1
  end
end
