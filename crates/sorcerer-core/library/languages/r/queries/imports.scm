; What a file sources, for conjure's related files and spellbook's "end of imports" anchor: only
; @import.path is captured, never a @name or a definition, so the file's units are unchanged.
; `source("models.R")` names a file; `library(x)` names a package, which is no file of the project.
(call
  function: (identifier) @_source
  arguments: (arguments
    argument: (argument value: (string content: (string_content) @import.path)))
  (#eq? @_source "source"))
