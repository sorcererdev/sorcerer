; tree-sitter-dart's queries/tags.scm, replaced (see SOURCES). This grammar writes a function as
; two siblings, a signature and then its `function_body`, with nothing around both. The definition
; capture is written on both, so the engine reads them as one run: a function or method is its
; signature and its body (textobjects.scm widens it over its doc comment and annotations). A
; class, mixin, extension or enum is the whole declaration.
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
    name: (identifier) @name) @definition.function
  .
  (function_body) @definition.function)

(_
  (method_signature
    (function_signature
      name: (identifier) @name)) @definition.method
  .
  (function_body) @definition.method)

(_
  (method_signature
    (getter_signature
      name: (identifier) @name)) @definition.method
  .
  (function_body) @definition.method)

(_
  (method_signature
    (setter_signature
      name: (identifier) @name)) @definition.method
  .
  (function_body) @definition.method)

(_
  (method_signature
    (constructor_signature
      name: (identifier) @name)) @definition.method
  .
  (function_body) @definition.method)

(_
  (method_signature
    (factory_constructor_signature
      .
      (identifier) @name)) @definition.method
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
