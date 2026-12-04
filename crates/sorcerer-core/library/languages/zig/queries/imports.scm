; What a file imports, for conjure's related files and spellbook's "end of imports" anchor:
; only @import.path is captured, never a @name or a definition, so the file's units are
; unchanged. `@import("models.zig")` names a file; `@import("std")` names no file in the
; project and so resolves to nothing.
(builtin_function
  (builtin_identifier) @_callee
  (arguments . (string (string_content) @import.path) .)
  (#eq? @_callee "@import"))
