local close_table = require("booking.close_table")
local Booking = require("booking.models")

describe("close_table", function()
  it("keeps the other tables", function()
    local kept = close_table.close_table({ Booking.new(1) }, 2)
    assert(kept[1]:is_for(1))
  end)
end)
