; Sorcerer's own (not vendored; the grammar ships no tags.scm). A function, a container
; (`const Name = struct/enum/union/opaque {…}`), a method (a function inside a container), and
; calls. A call's `@reference.call` is the whole call.
(source_file
  (function_declaration
    name: (identifier) @name) @definition.function)

(struct_declaration
  (function_declaration
    name: (identifier) @name) @definition.method)
(enum_declaration
  (function_declaration
    name: (identifier) @name) @definition.method)
(union_declaration
  (function_declaration
    name: (identifier) @name) @definition.method)
(opaque_declaration
  (function_declaration
    name: (identifier) @name) @definition.method)

(variable_declaration
  (identifier) @name
  [
    (struct_declaration)
    (enum_declaration)
    (union_declaration)
    (opaque_declaration)
  ]) @definition.class

(call_expression
  function: (identifier) @name) @reference.call
(call_expression
  function: (field_expression
    member: (identifier) @name)) @reference.call
(struct_initializer
  (identifier) @name) @reference.call
