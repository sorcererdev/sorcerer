module Booking.CloseTableTest exposing (suite)

import Booking.CloseTable exposing (closeTable)
import Booking.Models exposing (Table(..))
import Expect
import Test exposing (Test, describe, test)


suite : Test
suite =
    describe "closeTable"
        [ test "keeps the other tables" <|
            \_ ->
                closeTable [ { table = Indoor 1, guests = 2 } ] (Indoor 2)
                    |> Expect.equal [ { table = Indoor 1, guests = 2 } ]
        ]
