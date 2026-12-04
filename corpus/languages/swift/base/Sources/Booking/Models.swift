/// A table held for the night.
public struct Booking {
    public let table: Int

    /// Says whether the booking holds the table.
    public func isFor(_ table: Int) -> Bool {
        return self.table == table
    }
}

/// Something that can close a table.
public protocol Closing {
    func close(table: Int) -> [Booking]
}

extension Booking: CustomStringConvertible {
    public init(table: Int) {
        self.table = table
    }

    public var description: String { "table \(table)" }
}
