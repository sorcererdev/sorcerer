; What a file imports, for conjure's related files and spellbook's "end of imports" anchor:
; only @import.path is captured, never a @name or a definition, so the file's units are
; unchanged. The string is captured with its quotes; `[imports] separator` in language.toml
; takes them off. `package:` and `dart:` imports name no file beside this one and resolve to
; nothing.
(import_specification
  (configurable_uri
    (uri
      (string_literal) @import.path)))
