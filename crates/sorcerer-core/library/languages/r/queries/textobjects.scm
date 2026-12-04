; block
; call
(call) @call.outer

(arguments) @call.inner

; class
; comment
(comment) @comment.outer

; conditional
(if_statement
  condition: (_)? @conditional.inner) @conditional.outer

; function (sorcerer: a function is the whole assignment `f <- function(…) …`, the unit the tags
; capture, and its body is what sits inside the braces, or the one expression when there are no
; braces. The upstream pattern took the `function_definition` on the right as the outer and the
; whole body, braces included, as the inner; core finds a body only inside the definition's own
; outer, and an empty `{}` has no body.)
(binary_operator
  lhs: [(identifier) (string)]
  operator: ["<-" "="]
  rhs: (function_definition
    body: (braced_expression
      "{"
      _+ @function.inner
      "}"))) @function.outer

(binary_operator
  lhs: [(identifier) (string)]
  operator: ["<-" "="]
  rhs: (function_definition
    body: (_) @function.inner
    (#not-match? @function.inner "^\\{"))) @function.outer

; loop
[
  (while_statement)
  (repeat_statement)
  (for_statement)
] @loop.outer

(while_statement
  body: (_) @loop.inner)

(repeat_statement
  body: (_) @loop.inner)

(for_statement
  body: (_) @loop.inner)

; statement
(braced_expression
  (_) @statement.outer)

(program
  (_) @statement.outer)

; parameter
(parameters
  (comma) @parameter.outer
  .
  (_) @parameter.inner @parameter.outer)

(parameters
  .
  (_) @parameter.inner @parameter.outer
  .
  (comma)? @parameter.outer)

(arguments
  (comma)? @parameter.outer
  .
  (_) @parameter.inner @parameter.outer)

(arguments
  .
  (_) @parameter.inner @parameter.outer
  .
  (comma)? @parameter.outer)

; number
(float) @number.inner

; assignment
(binary_operator
  lhs: (_) @assignment.inner @assignment.lhs
  rhs: (_) @assignment.rhs) @assignment.outer
