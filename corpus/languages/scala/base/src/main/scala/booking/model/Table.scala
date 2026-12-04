package booking.model

/** A table of the restaurant. */
case class Table(number: Int, seats: Int)

/** Where a table is. */
enum Area {
  case Bar, Hall
}

trait Seated {
  def seatsLeft(): Int
}

object Tables {
  def seatsOf(table: Table): Int = table.seats

  def label(table: Table): String =
    val n = table.number
    s"table $n"
}
