; Sorcerer's own (not vendored): what stands for a body not written yet, so a body holding only
; this (and comments) is still empty. Read by core's facts (`@placeholder`): `Debug.todo` called
; with a message that starts `hole ` or `not implemented`.
(function_call_expr
  target: (value_expr
    name: (value_qid) @_todo)
  arg: (string_constant_expr) @_message
  (#eq? @_todo "Debug.todo")
  (#match? @_message "^\"(hole |not implemented)")) @placeholder
