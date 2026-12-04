; Sorcerer's own (not vendored): what stands for a body not written yet, so a body holding only
; these (and comments) is still empty (`@placeholder`): a `fatalError` whose message starts
; `hole ` or `not implemented`.
(statements
  (call_expression
    (simple_identifier) @_callee
    (call_suffix
      (value_arguments
        (value_argument
          value: (line_string_literal text: (line_str_text) @_message))))
    (#eq? @_callee "fatalError")
    (#match? @_message "^(hole |not implemented)")) @placeholder)
