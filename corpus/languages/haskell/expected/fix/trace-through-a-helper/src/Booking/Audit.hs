module Booking.Audit where

-- | Audit.
data Held = Held ()

-- | The helper.
todo_helper (Held value) = error "hole body: what the helper does with value under limit"
  where
    limit = error "hole limit: the largest value allowed"
