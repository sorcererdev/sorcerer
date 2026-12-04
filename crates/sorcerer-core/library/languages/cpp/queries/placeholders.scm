; Sorcerer's own (not vendored): what stands for a body not written yet, so a body holding only
; these (and comments) is still empty. Read by core's facts (`@placeholder`): a `throw` of a
; `std::logic_error` whose message starts `hole ` or `not implemented`.
(throw_statement
  (call_expression
    function: (qualified_identifier name: (identifier) @_error)
    arguments: (argument_list (string_literal) @_message))
  (#eq? @_error "logic_error")
  (#match? @_message "^\"(hole |not implemented)")) @placeholder
