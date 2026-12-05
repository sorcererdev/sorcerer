-- | A booking, and the table it holds.
module Booking.Models
  ( Guests
  , Table (..)
  , Booking (..)
  , Bookable (..)
  ) where

-- | How many people a booking is for.
type Guests = Int

-- | A table in the restaurant.
newtype Table = Table Int
  deriving (Eq, Show)

-- | A table held for the night.
data Booking = Booking
  { bookingTable :: Table
  , bookingGuests :: Guests
  }
  deriving (Eq, Show)

-- | Anything that can hold a table.
class Bookable a where
  holds :: a -> Table -> Bool

instance Bookable Booking where
  holds booking table = bookingTable booking == table

-- | Says whether the booking holds the table.
isFor :: Booking -> Table -> Bool
isFor booking table = holds booking table

-- | How many seats a table has.
seats :: Table -> Int
-- a table's number says its size
seats (Table 0) = 2
seats (Table n) = n + 2
