package booking.model

/** A table of the restaurant. */
data class Table(val number: Int, val seats: Int)

/** Where a table is. */
enum class Area { BAR, HALL }

interface Seated {
    fun seatsLeft(): Int
}

fun seatsOf(table: Table): Int = table.seats
