; Sorcerer's own (not vendored): what stands for a body not written yet, so a body holding only
; these (and comments) is still empty. Read by core's facts (`@placeholder`).
(call
  method: (identifier) @_method
  arguments: (argument_list . (constant) @_error)
  (#eq? @_method "raise")
  (#eq? @_error "NotImplementedError")) @placeholder
