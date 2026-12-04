; sorcerer: any `let` binding is a function-like unit, so its body is whatever follows the `=`
; (upstream took the body of a binding with parameters, or one bound to `fun` or `function`,
; so `let x = failwith "…"` had none and read as a function with no body).
(value_definition
  (let_binding
    body: (_) @function.inner)) @function.outer

; standalone function expression, e.g. List.iter ~f:(function | A | B -> body)
(parenthesized_expression
  (function_expression) @function.inner) @function.outer

; standalone function expression, e.g. List.iter ~f:(fun x -> body)
(parenthesized_expression
  (fun_expression) @function.inner) @function.outer

(method_definition
  body: (_) @function.inner) @function.outer

; let pattern = body (also matches let f x = expr due to grammar limits)
; Since we want @assignment.inner to match both pattern and body we have to split it into two:
(value_definition
  (let_binding
    pattern: (_) @assignment.lhs @assignment.inner)) @assignment.outer

(value_definition
  (let_binding
    body: (_) @assignment.rhs @assignment.inner))

; module M = struct ... end
(module_definition
  (module_binding
    body: (structure) @class.inner)) @class.outer

; struct ... end
(structure
  (_structure_item)+ @block.inner) @block.outer

(class_definition
  (class_binding
    body: (_) @class.inner)) @class.outer

(for_expression
  (do_clause
    (_) @loop.inner)) @loop.outer

(while_expression
  (do_clause
    (_) @loop.inner)) @loop.outer

(if_expression
  condition: (_)
  (then_clause
    (_) @conditional.inner)
  (else_clause
    (_) @conditional.inner)) @conditional.outer

(if_expression
  condition: (_)
  (then_clause
    (_) @conditional.inner)) @conditional.outer

(function_expression
  (match_case)+ @conditional.inner) @conditional.outer

(match_expression
  (match_case)+ @conditional.inner) @conditional.outer

(comment) @comment.outer

(parameter) @parameter.outer

(application_expression
  argument: (_) @parameter.outer) @call.outer

(application_expression
  argument: (_)+ @call.inner)

; parenthesized selections are handled well by vi(

; sorcerer: the statements of a body written `a; b; c`, so `start of` and `end of` land among
; them and a body holding only a placeholder reads as empty.
(sequence_expression
  (_) @statement.outer)

; sorcerer: every unit kind has a body capture, or it would read as an empty stub.
(type_definition
  (type_binding
    body: (_) @class.inner)) @class.outer

(module_type_definition
  body: (_) @class.inner) @class.outer

(class_type_definition
  (class_type_binding
    body: (_) @class.inner)) @class.outer
