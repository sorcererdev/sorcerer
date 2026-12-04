; Sorcerer's own (not vendored): what stands for a body not written yet, so a body holding only
; these (and comments) is still empty. Read by core's facts (`@placeholder`): `failwith` with a
; message that starts `hole ` or `not implemented`, and `assert false`.
(application_expression
  function: (value_path (value_name) @_failwith)
  argument: (string) @_message
  (#eq? @_failwith "failwith")
  (#match? @_message "^\"(hole |not implemented)")) @placeholder

(assert_expression
  expression: (boolean) @_false
  (#eq? @_false "false")) @placeholder
