(class_declaration
  body: (class_body
    .
    "{"
    _+ @class.inner
    "}")) @class.outer

(class_declaration
  body: (enum_class_body
    .
    "{"
    _+ @class.inner
    "}")) @class.outer

; a protocol's requirements (sorcerer: upstream had none, so a protocol unit would read as empty)
(protocol_declaration
  body: (protocol_body
    .
    "{"
    _+ @class.inner
    "}")) @class.outer

; initializers and deinitializers (sorcerer: upstream had none, so every one would read as empty)
(init_declaration
  body: (function_body
    .
    "{"
    _+ @function.inner
    "}")) @function.outer

(deinit_declaration
  body: (function_body
    .
    "{"
    _+ @function.inner
    "}")) @function.outer

(function_declaration
  body: (function_body
    .
    "{"
    _+ @function.inner
    "}")) @function.outer

(lambda_literal
  ("{"
    _+ @function.inner
    "}")) @function.outer

(call_suffix
  (value_arguments
    .
    "("
    _+ @call.inner
    ")")) @call.outer

; (sorcerer: the whole `value_argument` is the item, so it is a child of the argument list;
; upstream captured only its value)
(value_argument) @parameter.inner @parameter.outer

; statements (sorcerer: upstream had none; a body's statements are the children of its `statements`)
(statements
  (_) @statement.outer)

(comment) @comment.outer

(multiline_comment) @comment.outer
