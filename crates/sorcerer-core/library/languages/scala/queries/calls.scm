; Sorcerer's own (not vendored): what tags.scm does not tag as a definition or a call. A `def`
; with no body (a trait's abstract method) is a function; a method call `a.f(x)` and `new X(…)`
; are calls, each the whole call.
(function_declaration
  name: (identifier) @name) @definition.function
(call_expression
  function: (field_expression
    field: (identifier) @name)) @reference.call
(instance_expression
  (type_identifier) @name) @reference.call
(instance_expression
  (generic_type
    type: (type_identifier) @name)) @reference.call
