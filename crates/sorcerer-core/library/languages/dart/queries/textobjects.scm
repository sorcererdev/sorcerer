; class (sorcerer: a class's annotations are inside its node already; its doc comments directly
; above it join it as a run of `@class.outer`, one span)
((documentation_comment)+ @class.outer
  .
  [
    (class_definition)
    (mixin_declaration)
    (extension_declaration)
    (enum_declaration)
  ] @class.outer)

; (sorcerer: the body capture holds the items inside the braces, so an empty body is told from one
; with members; upstream captured the whole body)
(class_definition
  body: (class_body
    .
    "{"
    _+ @class.inner
    "}")) @class.outer

(mixin_declaration
  (class_body
    .
    "{"
    _+ @class.inner
    "}")) @class.outer

(enum_declaration
  body: (enum_body
    .
    "{"
    _+ @class.inner
    "}")) @class.outer

(extension_declaration
  body: (extension_body
    .
    "{"
    _+ @class.inner
    "}")) @class.outer

; function/method (sorcerer: the unit is its signature and its `function_body`, see tags.scm;
; upstream's outer, the annotations, signature and body together, is a run of `@function.outer`
; the engine reads as one span, here with the doc comments too, and only from the nodes directly
; before the signature). A `function_body` alone stays an outer, and a local function is one: they
; mark a local function, its parameters and its body as a smaller definition, not the unit's own.
; A block body, and an `=>` body.
([
  (documentation_comment)
  (annotation)
]+ @function.outer
  .
  [
    (function_signature)
    (method_signature)
  ] @function.outer
  .
  (function_body) @function.outer)

(function_body) @function.outer

(local_function_declaration) @function.outer

(function_body
  (block
    .
    "{"
    _+ @function.inner
    "}"))

(function_body
  "=>"
  _+ @function.inner
  ";")

; parameter
[
  (formal_parameter)
  (normal_parameter_type)
  (type_parameter)
] @parameter.inner

("," @parameter.outer
  .
  [
    (formal_parameter)
    (normal_parameter_type)
    (type_parameter)
  ] @parameter.outer)

([
  (formal_parameter)
  (normal_parameter_type)
  (type_parameter)
] @parameter.outer
  .
  "," @parameter.outer)

; TODO: (_)* not supported yet -> for now this works correctly only with simple arguments
(arguments
  .
  (_) @parameter.inner @parameter.outer
  .
  ","? @parameter.outer)

(arguments
  "," @parameter.outer
  .
  (_) @parameter.inner @parameter.outer)

; call
((identifier) @call.outer
  .
  (selector
    (argument_part) @call.outer))

((identifier)
  .
  (selector
    (argument_part
      (arguments
        .
        "("
        _+ @call.inner
        ")"))))

; block
(block) @block.outer

; conditional
(if_statement
  [
    condition: (_)
    consequence: (_)
    alternative: (_)?
  ] @conditional.inner) @conditional.outer

(switch_statement
  body: (switch_block) @conditional.inner) @conditional.outer

(conditional_expression
  [
    consequence: (_)
    alternative: (_)
  ] @conditional.inner) @conditional.outer

; loop
(for_statement
  body: (block) @loop.inner) @loop.outer

(while_statement
  body: (block) @loop.inner) @loop.outer

(do_statement
  body: (block) @loop.inner) @loop.outer

; comment
[
  (comment)
  (documentation_comment)
] @comment.outer

; statement (sorcerer: every child of a block, as upstream's list left out declarations such as
; `var x = 1;`, which would make a body of a declaration and a placeholder look empty)
(block
  (_) @statement.outer)
