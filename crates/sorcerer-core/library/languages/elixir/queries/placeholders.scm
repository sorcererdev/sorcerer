; Sorcerer's own (not vendored): what stands for a body not written yet, so a body holding only
; these (and comments) is still empty. Read by core's facts (`@placeholder`): `raise "hole …"`
; and `raise "not implemented"`.
(call
  target: (identifier) @_raise
  (arguments (string (quoted_content) @_message))
  (#eq? @_raise "raise")
  (#match? @_message "^(hole |not implemented)")) @placeholder
