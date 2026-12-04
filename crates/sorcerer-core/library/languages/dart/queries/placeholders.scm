; Sorcerer's own (not vendored): what stands for a body not written yet, so a body holding only
; these (and comments) is still empty (`@placeholder`): `throw UnimplementedError('hole …')` or
; `throw UnimplementedError('not implemented')`, as a statement or as an `=>` body.
(expression_statement
  (throw_expression
    (identifier) @_error
    (selector
      (argument_part
        (arguments
          (argument (string_literal) @_message)))))
  (#eq? @_error "UnimplementedError")
  (#match? @_message "^[\"'](hole |not implemented)")) @placeholder

(function_body
  (throw_expression
    (identifier) @_error
    (selector
      (argument_part
        (arguments
          (argument (string_literal) @_message)))))
  (#eq? @_error "UnimplementedError")
  (#match? @_message "^[\"'](hole |not implemented)")) @placeholder
