; Sorcerer's own (not vendored): what stands for a body not written yet, so a body holding only
; these (and comments) is still empty. Read by core's facts (`@placeholder`): a call of `abort`.
(expression_statement
  (call_expression function: (identifier) @_abort)
  (#eq? @_abort "abort")) @placeholder
