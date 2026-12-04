import 'package:booking/close_table.dart';
import 'package:booking/models.dart';
import 'package:test/test.dart';

void main() {
  test('closeTable keeps the other tables', () {
    final kept = closeTable([Booking(1)], 2);
    expect(kept[0].table, 1);
  });
}
