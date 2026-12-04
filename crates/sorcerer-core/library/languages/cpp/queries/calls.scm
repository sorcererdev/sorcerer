; Sorcerer's own (not vendored): the upstream tags.scm has no calls. A call of a function, of a
; method (`table.close()`, `table->close()`), of a qualified function (`Booking::make()`,
; `std::move(x)`), and `new X(…)`; the whole call is the capture, its callee the name.
(call_expression
  function: (identifier) @name) @reference.call
(call_expression
  function: (field_expression field: (field_identifier) @name)) @reference.call
(call_expression
  function: (qualified_identifier name: (identifier) @name)) @reference.call
(call_expression
  function: (template_function name: (identifier) @name)) @reference.call
(new_expression
  type: (type_identifier) @name) @reference.call
