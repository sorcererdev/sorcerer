module Booking.Audit exposing (..)


{-| Audit.
-}
type alias Held =
    { value : () }


{-| The helper.
-}
todo_helper held =
    let
        limit =
            Debug.todo "hole limit: the largest value allowed"
    in
    Debug.todo "hole body: what the helper does with held under limit"
