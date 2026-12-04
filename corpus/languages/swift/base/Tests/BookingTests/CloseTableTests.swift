import XCTest
@testable import Booking

final class CloseTableTests: XCTestCase {
    func testKeepsTheOtherTables() {
        let kept = closeTable([Booking(table: 1)], table: 2)
        XCTAssertEqual(kept[0].table, 1)
    }
}
