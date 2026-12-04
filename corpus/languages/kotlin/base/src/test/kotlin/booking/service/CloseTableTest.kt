package booking.service

import booking.model.Booking

class CloseTableTest {
    fun keepsTheOtherTables() {
        val kept = CloseTable().closeTable(listOf(Booking(1)), 2)
        check(kept[0].isFor(1))
    }
}
