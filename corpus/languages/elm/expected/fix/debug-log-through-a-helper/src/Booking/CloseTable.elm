module Booking.CloseTable exposing (closeTable)

import Booking.Models exposing (Booking, Table)


{-| Closes a table for the night.
-}
closeTable : List Booking -> Table -> List Booking
closeTable bookings table =
    Debug.todo "hole audit_call: the same as Debug.log closing bookings through the helper"
