package booking.service

import booking.model.Booking

class CloseTableSpec {
  def keepsTheOtherTables(): Unit = {
    val kept = new CloseTable().closeTable(List(new Booking(1)), 2)
    assert(kept.head.isFor(1))
  }
}
