; a class, object, trait or enum: its body is each member inside it
(class_definition) @class.outer

(object_definition) @class.outer

(trait_definition) @class.outer

(enum_definition) @class.outer

(template_body
  (_) @class.inner)

(enum_body
  (_) @class.inner)

(function_definition) @function.outer

(function_declaration) @function.outer

; the body of a def: each statement of a braced body (an empty `{}` has none), or what follows
; the `=` otherwise
(function_definition
  body: (block
    (_) @function.inner))

(function_definition
  body: (_) @function.inner
  (#not-match? @function.inner "^\\{"))

; the statements of a block, which `start of` and `end of` a function land beside
(block
  (_) @statement.outer)

(indented_block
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

; arguments
(arguments
  "," @parameter.outer
  .
  (_) @parameter.inner @parameter.outer)

(arguments
  .
  (_) @parameter.inner @parameter.outer
  .
  ","? @parameter.outer)

(case_clause
  body: (_) @conditional.inner) @conditional.outer

[
  (comment)
  (block_comment)
] @comment.outer

; a case class with no body, or an empty one (`{}` or only comments), declares data: its name
; stands for its body, so it is not a stub. A case class with members keeps its members as its body.
(class_definition
  "case"
  name: (identifier) @class.inner
  !body)

(class_definition
  "case"
  name: (identifier) @class.inner
  body: (template_body
    .
    "{"
    .
    "}"
    .))

(class_definition
  "case"
  name: (identifier) @class.inner
  body: (template_body
    "{"
    .
    [
      (comment)
      (block_comment)
    ]+
    .
    "}"))

; a class with parameters and no body (`class Table(n: Int)`) declares data too: the parameters
; are its body
(class_definition
  class_parameters: (class_parameters
    (class_parameter)) @class.inner
  !body)
