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

; the `=>` body's expression is the body's one item, so it is the placeholder (the
; `function_body` around it is not an item)
(function_body
  (throw_expression
    .
    (identifier) @_error
    (selector
      (argument_part))) @placeholder
  (#eq? @_error "UnimplementedError"))
