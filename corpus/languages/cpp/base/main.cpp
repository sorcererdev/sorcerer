#include "booking/booking.hpp"

int main() {
    booking::Booking booking(1);
    return booking.is_for(1) ? 0 : 1;
}
