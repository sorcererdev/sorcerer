; What a file imports: `import Booking.Models (Booking)` is the module `Booking.Models`. Only
; @import.path is captured, never a @name or a definition, so the file's units are unchanged.
(import
  module: (module) @import.path)
