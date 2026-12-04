; Sorcerer's own (not vendored): what stands for a body not written yet, so a body holding only
; this (and comments) is still empty. Read by core's facts (`@placeholder`): any `Debug.todo`
; call, whatever its message (Elm's own "not written yet", as Rust's `todo!()`).
(function_call_expr
  target: (value_expr
    name: (value_qid) @_todo)
  (#eq? @_todo "Debug.todo")) @placeholder
