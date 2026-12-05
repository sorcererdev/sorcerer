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

; A call. This grammar has no call node: `repo.save(a, b)` is `repo`, then a selector `.save`,
; then a selector holding the argument part `(a, b)`, side by side. The call capture is written
; on what is called and on the argument part, so the engine reads one run from the head of the
; chain to the `( … )`; the name is the identifier just before it (`save`).
;
; `g(1)`: an identifier and its argument part.
((identifier) @reference.call @name
  .
  (selector
    (argument_part)) @reference.call)

; `repo.save(a, b)`, `a.b(1).c(2)`, `this.m()`, `super.n()`, `x?.y()`: the chain's head, any
; selectors, the selector naming the method, its argument part. A match may also start at a
; selector inside the chain (`.b(1).c(2)`); the engine keeps, of the calls ending at one argument
; part, the one that starts first, which is the chain's head. A `.` anchor does not skip a
; comment, so the comments a formatted chain has between its lines are written in; without them a
; comment in the chain would be the only node before the selectors and so the call's head.
((_) @reference.call
  .
  [
    (selector)
    (unconditional_assignable_selector)
    (comment)
  ]*
  .
  [
    (selector
      [
        (unconditional_assignable_selector
          (identifier) @name)
        (conditional_assignable_selector
          (identifier) @name)
      ])
    (unconditional_assignable_selector
      (identifier) @name)
  ]
  .
  (comment)*
  .
  (selector
    (argument_part)) @reference.call)
