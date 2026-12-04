#ifndef BOOKING_MODEL_H
#define BOOKING_MODEL_H

/* A booking is a table held for the night. */
struct Booking {
    int table;
};

enum Mood { QUIET, BUSY };

typedef struct {
    int seats;
} Table;

typedef unsigned int TableId;

int booking_is_for(const struct Booking *booking, int table);

#endif
