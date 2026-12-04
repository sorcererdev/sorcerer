; What a file brings in, for conjure's related files and spellbook's "end of imports" anchor: only
; @import.path is captured, never a @name or a definition, so the file's units are unchanged. The
; path is a module's name (`Booking.CloseTable`); `[imports]` turns it into a file.
(call
  target: (identifier) @_directive
  (arguments (alias) @import.path)
  (#any-of? @_directive "alias" "import" "require" "use"))
