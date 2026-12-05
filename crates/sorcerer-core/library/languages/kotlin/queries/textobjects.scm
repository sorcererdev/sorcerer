; a class, object or companion object: its body is each member inside the braces
(class_declaration) @class.outer

(object_declaration) @class.outer

(companion_object) @class.outer

(class_body
  (_) @class.inner)

(enum_class_body
  (_) @class.inner)

(function_declaration) @function.outer

; the body of a function: each statement of a block body, or the expression of an `= x` body
(function_declaration
  (function_body
    (statements
      (_) @function.inner)))

(function_declaration
  (function_body
    "="
    (_) @function.inner))

(secondary_constructor) @function.outer

; the statements of a block, which `start of` and `end of` a function land beside
(statements
  (_) @statement.outer)

; parameters
(function_value_parameters
  "," @parameter.outer
  .
  (parameter) @parameter.inner @parameter.outer)

(function_value_parameters
  .
  (parameter) @parameter.inner @parameter.outer
  .
  ","? @parameter.outer)

; arguments
(value_arguments
  "," @parameter.outer
  .
  (value_argument) @parameter.inner @parameter.outer)

(value_arguments
  .
  (value_argument) @parameter.inner @parameter.outer
  .
  ","? @parameter.outer)

[
  (line_comment)
  (multiline_comment)
] @comment.outer

(if_expression
  (control_structure_body) @conditional.inner) @conditional.outer

(when_expression
  (when_entry) @conditional.inner) @conditional.outer

[
  (for_statement
    (control_structure_body) @loop.inner)
  (while_statement
    (control_structure_body) @loop.inner)
] @loop.outer

[
  (integer_literal)
  (real_literal)
] @number.inner

; a data class with no body, or an empty one (`{}` or only comments), declares data: its name
; stands for its body, so it is not a stub. A data class with members keeps its members as its body.
(class_declaration
  (modifiers
    (class_modifier
      "data"))
  (type_identifier) @class.inner
  [
    (primary_constructor)
    (delegation_specifier)
    (type_constraints)
    (type_parameters)
  ] .)

(class_declaration
  (modifiers
    (class_modifier
      "data"))
  (type_identifier) @class.inner
  (class_body
    .
    "{"
    .
    "}"
    .))

(class_declaration
  (modifiers
    (class_modifier
      "data"))
  (type_identifier) @class.inner
  (class_body
    "{"
    .
    [
      (line_comment)
      (multiline_comment)
    ]+
    .
    "}"))

; a class with constructor parameters and no body (`class Table(val n: Int)`) declares data too:
; the parameters are its body
(class_declaration
  (primary_constructor
    (class_parameter)) @class.inner
  .)
