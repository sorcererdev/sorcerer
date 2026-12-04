package booking.model

/** A table held for the night. */
class Booking(table: Int) {
  def isFor(other: Int): Boolean = {
    table == other
  }
}
