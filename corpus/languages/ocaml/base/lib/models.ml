(* A booking, and the table it holds. *)

(* How many people a booking is for. *)
type guests = int

(* A table in the restaurant. *)
type table = Indoor of int | Terrace of int

(* A table held for the night. *)
type booking = { table : table; guests : guests }

module Table = struct
  (* Says whether two tables are the same one. *)
  let same a b = a = b
end

(* Says whether the booking holds the table. *)
let is_for booking table = Table.same booking.table table
