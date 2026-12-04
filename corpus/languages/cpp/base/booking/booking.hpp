#pragma once

namespace booking {

// A booking is a table held for the night.
class Booking {
public:
    explicit Booking(int table);
    Booking(const Booking &other) = default;

    // Whether the booking holds the table.
    bool is_for(int table) const { return table_ == table; }

    // Closes the table for the night.
    void close();

private:
    int table_;
};

struct Seating {
    int seats;
};

enum class Mood { Quiet, Busy };

using TableId = unsigned int;

template <typename T>
T first_of(const T *items) {
    return items[0];
}

}  // namespace booking
