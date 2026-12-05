(apply
  .
  function: (_)
  _+ @call.inner) @call.outer

(infix
  (_)
  [
    (infix_id
      (variable)) ; x `plus` y
    (operator) ; x + y
  ]
  (_)) @call.outer

(decl/function) @function.outer

; sorcerer: the body of an equation is the expression after its `=` (upstream took the `match`
; of a function with arguments only, so `x = undefined` had no body and `f x = undefined` did).
; With guards, each guarded expression is a body item.
(decl/function
  match: (match
    expression: (_) @function.inner))

(declarations
  (bind
    match: (match
      expression: (_) @function.inner)) @function.outer)

; also treat function signature as @function.outer
(signature) @function.outer

; sorcerer: a function's whole is its signature, the comments or pragmas between, and the first
; equation of the same name (upstream's signature-then-function pattern, which a comment between
; stopped: a `.` anchor does not skip one). Several `@function.outer` in one match are one run, so
; the unit's span starts at the signature.
((signature
  name: (_) @_signature) @function.outer
  .
  [
    (comment)
    (pragma)
  ]*
  .
  [
    (function
      name: (_) @_function)
    (bind
      name: (_) @_function)
  ] @function.outer
  (#eq? @_signature @_function))

; sorcerer: the same with the signature's haddock, which then starts the whole
((haddock) @function.outer
  .
  (signature
    name: (_) @_signature) @function.outer
  .
  [
    (comment)
    (pragma)
  ]*
  .
  [
    (function
      name: (_) @_function)
    (bind
      name: (_) @_function)
  ] @function.outer
  (#eq? @_signature @_function))

; sorcerer: the haddock of a file's first declaration sits outside `declarations`: beside it, or
; as the last child of the imports
(haskell
  [
    (haddock) @function.outer
    (imports
      (haddock) @function.outer .)
  ]
  .
  (declarations
    .
    (signature
      name: (_) @_signature) @function.outer
    .
    [
      (comment)
      (pragma)
    ]*
    .
    [
      (function
        name: (_) @_function)
      (bind
        name: (_) @_function)
    ] @function.outer)
  (#eq? @_signature @_function))

; sorcerer: a type's or a class's haddock is part of it, wherever the haddock sits (see above)
((haddock) @class.outer
  .
  [
    (data_type)
    (newtype)
    (type_synonym)
    (class)
  ] @class.outer)

(haskell
  [
    (haddock) @class.outer
    (imports
      (haddock) @class.outer .)
  ]
  .
  (declarations
    .
    [
      (data_type)
      (newtype)
      (type_synonym)
      (class)
    ] @class.outer))

(class) @class.outer

; sorcerer: the body of a class or an instance is its declarations (upstream's `"where"? . _`
; took the instance's name when there was no `where`).
(class
  declarations: (_) @class.inner)

(instance
  declarations: (_) @class.inner) @class.outer

(comment) @comment.outer

(haddock) @comment.outer

(expression/conditional) @conditional.outer

(expression/conditional
  (_) @conditional.inner)

; e.g. forM [1..10] $ \i -> do...
(infix
  (apply
    (name) @_name
    (#any-of? @_name "for" "for_" "forM" "forM_"))
  (operator) @_op
  (#eq? @_op "$")
  (lambda
    (_)
    (_) @loop.inner)) @loop.outer

; e.g. forM [1..10] print
(apply
  (name) @_name
  (#any-of? @_name "for" "for_" "forM" "forM_")
  (_)
  (_) @loop.inner) @loop.outer

; e.g. func x
(function
  (patterns
    (_) @parameter.outer))

; e.g. func mb@(Just x)
(function
  (patterns
    (parens
      (_) @parameter.inner)))

(function
  (patterns
    (as
      (parens
        (_) @parameter.inner))))

(signature
  (context
    (function
      (type/apply) @parameter.inner)))

(signature
  (context
    (function
      (type/name) @parameter.inner)))

(signature
  (function
    (type/apply) @parameter.inner))

(signature
  (function
    (type/name) @parameter.inner))

(signature
  (type/apply) @parameter.inner)

(signature
  (type/name) @parameter.inner)

; sorcerer: a body that is a `do` block holds its statements, so `start of` and `end of` a
; function land among them and a block with nothing but a placeholder reads as empty.
(do
  statement: (_) @statement.outer)

; sorcerer: every unit kind has a body capture, or it would read as an empty stub.
(data_type
  constructors: (_) @class.inner) @class.outer

(newtype
  constructor: (_) @class.inner) @class.outer

(type_synonym
  type: (_) @class.inner) @class.outer
