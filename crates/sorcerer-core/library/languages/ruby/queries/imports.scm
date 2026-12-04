; What a file requires, for conjure's related files and spellbook's "end of imports" anchor: only
; @import.path is captured, never a @name or a definition, so the file's units are unchanged.
; `require_relative "x"` and `require "a/b"` name `x` and `a/b`.
(call
  method: (identifier) @_method
  arguments: (argument_list (string (string_content) @import.path))
  (#any-of? @_method "require" "require_relative"))
