; Sorcerer's own (not vendored): what stands for a body not written yet, so a body holding only
; these (and comments) is still empty (`@placeholder`): `throw UnimplementedError(…)` with any
; message or none (Dart's own "not written yet", as C#'s NotImplementedException), as a
; statement or as an `=>` body.
(expression_statement
  (throw_expression
    .
    (identifier) @_error
    (selector
      (argument_part)))
  (#eq? @_error "UnimplementedError")) @placeholder

(function_body
  (throw_expression
    .
    (identifier) @_error
    (selector
      (argument_part)))
  (#eq? @_error "UnimplementedError")) @placeholder
