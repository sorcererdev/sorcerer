module Booking.CloseTable (closeTable) where

import Booking.Models (Booking, Table)

-- | Closes a table for the night.
closeTable :: [Booking] -> Table -> [Booking]
closeTable bookings table =
  do
    error "hole audit_call: the same as traceM closing through the helper"
    undefined
