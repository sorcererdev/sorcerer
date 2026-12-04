#include "model.h"

int close_table(struct Booking *bookings, int count, int table);

int main(void) {
    struct Booking kept[1] = {{1}};
    return close_table(kept, 1, 2) == 1 ? 0 : 1;
}
