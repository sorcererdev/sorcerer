; What a file imports: `import Booking.Models exposing (Booking)` is the module `Booking.Models`.
; Only @import.path is captured, never a @name or a definition, so the file's units are
; unchanged.
(import_clause
  moduleName: (upper_case_qid) @import.path)
