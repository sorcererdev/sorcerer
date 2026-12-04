# A booking is a table held for the night.
new_booking <- function(table) {
  list(table = table)
}

# Says whether the booking holds the table.
is_for = function(booking, table) booking$table == table

# Joins a booking's table to a label.
`%+%` <- function(label, booking) paste(label, booking$table)
