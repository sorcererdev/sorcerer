; Sorcerer's own (not vendored): what stands for a body not written yet, so a body holding only
; these (and comments) is still empty. Read by core's facts (`@placeholder`): `stop("hole …")`,
; `stop("not implemented")` and `.NotYetImplemented()`.
(call
  function: (identifier) @_stop
  arguments: (arguments
    argument: (argument value: (string content: (string_content) @_message)))
  (#eq? @_stop "stop")
  (#match? @_message "^(hole |not implemented)")) @placeholder
(call function: (identifier) @_not_yet (#eq? @_not_yet ".NotYetImplemented")) @placeholder
