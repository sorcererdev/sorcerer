#include <stdlib.h>
#include "model.h"

/* Closes a table for the night. */
int close_table(struct Booking *bookings, int count, int table) {
    abort();
}

int booking_is_for(const struct Booking *booking, int table) {
    return booking->table == table;
}
