-- A table held for the night.
local Booking = {}
Booking.__index = Booking

function Booking.new(table_number)
  return setmetatable({ table = table_number }, Booking)
end

function Booking:is_for(other)
  return self.table == other
end

return Booking
