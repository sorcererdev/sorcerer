/// A table held for the night.
class Booking {
  final int table;

  Booking(this.table);

  /// Says whether the booking holds the table.
  bool isFor(int table) {
    return this.table == table;
  }
}

/// What a booking is doing.
enum Status { held, closed }

/// Something that can close a table.
mixin Closing {
  bool isClosed = false;

  void close(int table) {
    isClosed = true;
  }
}

extension Next on Booking {
  Booking get next => Booking(table + 1);
}

/// How a table is seated.
abstract class Seating {
  /// How many sit at the table.
  int seatsAt(int table);

  /// Says how many more fit.
  @Deprecated('use seatsAt')
  int roomAt(
    int table,
    int seated,
  ) {
    return seatsAt(table) - seated;
  }
}
