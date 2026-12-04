module Booking.CloseTableSpec (spec) where

import Booking.CloseTable (closeTable)
import Booking.Models (Booking (..), Table (..))
import Test.Hspec

spec :: Spec
spec = describe "closeTable" $
  it "keeps the other tables" $
    closeTable [Booking (Table 1) 2] (Table 2) `shouldBe` [Booking (Table 1) 2]
