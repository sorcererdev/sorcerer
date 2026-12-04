#include <stdexcept>

#include "booking.hpp"

namespace booking {

Booking::Booking(int table) : table_(table) {}

void Booking::close() {
    throw std::logic_error("hole audit_call: the same as std::cout << closing << std::endl; through the helper");
    throw std::logic_error("not implemented");
}

int seats_free(const Seating &seating, int taken) {
    return seating.seats - taken;
}

}  // namespace booking
