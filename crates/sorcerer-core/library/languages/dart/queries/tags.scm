; tree-sitter-dart's queries/tags.scm, replaced (see SOURCES). This grammar writes a function as
; two siblings, a signature and then its `function_body`, with nothing around both; a unit is one
; node, so a function or method is its `function_body` (the lines from its `{` or `=>` to its end),
; named by the signature just before it. A class, mixin, extension or enum is the whole
; declaration.
(class_definition
  name: (identifier) @name) @definition.class

(mixin_declaration
  (identifier) @name) @definition.class

(extension_declaration
  name: (identifier) @name) @definition.class

(enum_declaration
  name: (identifier) @name) @definition.class

(program
  (function_signature
    name: (identifier) @name)
  .
  (function_body) @definition.function)

(_
  (method_signature
    (function_signature
      name: (identifier) @name))
  .
  (function_body) @definition.method)

(_
  (method_signature
    (getter_signature
      name: (identifier) @name))
  .
  (function_body) @definition.method)

(_
  (method_signature
    (setter_signature
      name: (identifier) @name))
  .
  (function_body) @definition.method)

(_
  (method_signature
    (constructor_signature
      name: (identifier) @name))
  .
  (function_body) @definition.method)

(_
  (method_signature
    (factory_constructor_signature
      .
      (identifier) @name))
  .
  (function_body) @definition.method)

; a call: the `( … )` of an argument part, named by what comes just before it (`f` in `f(x)`,
; `isFor` in `b.isFor(x)`)
((identifier) @name
  .
  (selector
    (argument_part) @reference.call))

((selector
  (unconditional_assignable_selector
    (identifier) @name))
  .
  (selector
    (argument_part) @reference.call))
