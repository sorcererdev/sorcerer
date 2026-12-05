module Booking.Models exposing (Booking, Guests, Table(..), isFor)

{-| A booking, and the table it holds.
-}


{-| How many people a booking is for.
-}
type alias Guests =
    Int


{-| A table in the restaurant.
-}
type Table
    = Indoor Int
    | Terrace Int


{-| A table held for the night.
-}
type alias Booking =
    { table : Table
    , guests : Guests
    }


{-| Says whether the booking holds the table.
-}
isFor : Booking -> Table -> Bool
isFor booking table =
    booking.table == table


{-| The seats a table has.
-}
seats : Table -> Int
-- a terrace table seats two more
seats table =
    case table of
        Indoor n ->
            n

        Terrace n ->
            n + 2
