; "Classes": a container held by a `const` (sorcerer: enum, union and opaque too, so every
; container unit has a body capture; upstream had struct only)
(variable_declaration
  [
    (struct_declaration)
    (enum_declaration)
    (union_declaration)
    (opaque_declaration)
  ]) @class.outer

(variable_declaration
  (struct_declaration
    "{"
    _+ @class.inner
    "}"))

(variable_declaration
  (enum_declaration
    "{"
    _+ @class.inner
    "}"))

(variable_declaration
  (union_declaration
    "{"
    _+ @class.inner
    "}"))

(variable_declaration
  (opaque_declaration
    "{"
    _+ @class.inner
    "}"))

; functions
(function_declaration) @function.outer

(function_declaration
  body: (block
    .
    "{"
    _+ @function.inner
    "}"))

; loops
(for_statement) @loop.outer

(for_statement
  body: (_) @loop.inner)

(while_statement) @loop.outer

(while_statement
  body: (_) @loop.inner)

; blocks
(block) @block.outer

(block
  "{"
  _+ @block.inner
  "}")

; statements (sorcerer: a block's children, since `statement` is not a node of this grammar's trees)
(block
  (_) @statement.outer)

; parameters
(parameters
  "," @parameter.outer
  .
  (parameter) @parameter.inner @parameter.outer)

(parameters
  .
  (parameter) @parameter.inner @parameter.outer
  .
  ","? @parameter.outer)

; comments
(comment) @comment.outer

; conditionals
(if_statement) @conditional.outer

(if_statement
  condition: (_) @conditional.inner)

(if_statement
  body: (_) @conditional.inner)

(switch_expression) @conditional.outer

(switch_expression
  "("
  (_) @conditional.inner
  ")")

(switch_expression
  "{"
  _+ @conditional.inner
  "}")

(while_statement
  condition: (_) @conditional.inner)
