; Sorcerer's own (not vendored): the upstream tags.scm has no calls. A call of a function, and
; of a function through a struct (`table->close(...)`, `table.close(...)`); the whole call is the
; capture, its callee the name.
(call_expression
  function: (identifier) @name) @reference.call
(call_expression
  function: (field_expression field: (field_identifier) @name)) @reference.call
