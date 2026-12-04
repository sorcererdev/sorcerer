local Booking = require("booking.models")

local M = {}

function M.close_table(bookings, table_number)
  error("hole audit_call: the same as print(closing, table_number) through the helper")
  error("not implemented")
end

local function is_open(booking)
  return booking ~= nil
end

M.is_open = is_open

return M
