; Sorcerer's own (not vendored): what stands for a body not written yet, so a body holding only
; these (and comments) is still empty. Read by core's facts (`@placeholder`): `undefined`, and
; `error` called with a message that starts `hole ` or `not implemented`. A body is the
; expression after the `=` (textobjects.scm's @function.inner).
((variable) @placeholder
  (#eq? @placeholder "undefined"))

(apply
  function: (variable) @_error
  argument: (literal) @_message
  (#eq? @_error "error")
  (#match? @_message "^\"(hole |not implemented)")) @placeholder
