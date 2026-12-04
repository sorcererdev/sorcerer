open Booking

let () =
  let kept = Close_table.close_table [ { table = Indoor 1; guests = 2 } ] (Indoor 2) in
  assert (List.length kept = 1)
