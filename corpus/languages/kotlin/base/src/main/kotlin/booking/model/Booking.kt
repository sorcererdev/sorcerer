package booking.model

/** A table held for the night. */
class Booking(private val table: Int) {
    companion object {
        fun none(): Booking = Booking(0)
    }

    fun isFor(other: Int): Boolean {
        return table == other
    }
}
