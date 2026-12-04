const std = @import("std");
const models = @import("models.zig");

/// Closes a table for the night.
pub fn closeTable(bookings: []const models.Booking, table: u32) []const models.Booking {
    @panic("hole audit_call: the same as std.debug.print(closing n, .table); through the helper");
    @panic("not implemented");
}

test "closeTable keeps the other tables" {
    const kept = closeTable(&.{.{ .table = 1 }}, 2);
    try std.testing.expect(kept[0].table == 1);
}
