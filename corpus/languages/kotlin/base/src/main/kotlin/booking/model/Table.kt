package booking.model

/** A table of the restaurant. */
data class Table(val number: Int, val seats: Int)

/** Where a table is. */
enum class Area { BAR, HALL }

interface Seated {
    fun seatsLeft(): Int
}

fun seatsOf(table: Table): Int = table.seats

/** A data class with no parameters. */
data class Nothing()

/** A data class with a supertype. */
data class Named(val label: String) : Comparable<Named>

/** A data class with an empty body. */
data class Empty(val n: Int) {}

/** A class declared by its constructor parameters. */
class Plain(val n: Int)

/** A data class with only a comment in its body. */
data class Quiet() {
    // nothing yet
}

/** A data class with a member. */
data class Counted(val n: Int) {
    fun twice(): Int = n * 2
}

/** A class with parameters and a member. */
class Holder(val a: Int) {
    fun again(): Int = a
}

/** A class with parameters and an empty body. */
class Hollow(val a: Int) {}
