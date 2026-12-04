; What a file `require`s, for conjure's related files and spellbook's "end of imports" anchor:
; only @import.path is captured, never a @name or a definition, so the file's units are
; unchanged. `require("a.b")` names `a.b`.
(function_call
  name: (identifier) @_function
  arguments: (arguments (string content: (string_content) @import.path))
  (#eq? @_function "require"))
