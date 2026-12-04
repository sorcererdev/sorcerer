#include "booking/model.h"

int main(void) {
    struct Booking booking = {1};
    return booking_is_for(&booking, 1) ? 0 : 1;
}
