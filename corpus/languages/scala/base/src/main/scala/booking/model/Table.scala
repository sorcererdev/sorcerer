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

/** A case class with no parameters. */
case class Nothing()

/** A case class with a supertype. */
case class Named(label: String) extends Seated

/** A case class with an empty body. */
case class Empty(n: Int) {}

/** A class declared by its parameters. */
class Plain(n: Int)

/** A case class with only a comment in its body. */
case class Quiet() {
  // nothing yet
}

/** A case class with a member. */
case class Counted(n: Int) {
  def twice(): Int = n * 2
}

/** A class with parameters and a member. */
class Holder(a: Int) {
  def again(): Int = a
}

/** A class with parameters and an empty body. */
class Hollow(a: Int) {}
