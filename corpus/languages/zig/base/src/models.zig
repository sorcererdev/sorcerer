//! A booking and the table it holds.

/// A table held for the night.
pub const Booking = struct {
    table: u32,

    /// Says whether the booking holds the table.
    pub fn isFor(self: Booking, table: u32) bool {
        return self.table == table;
    }
};
