; Sorcerer's own (not vendored): what tags.scm does not tag as a definition. An enum is a class,
; for the units. Upstream marks a method `@definition.function`; tags.scm here marks it a
; method, and `new X(…)` stays upstream's `@reference.class`, which `call X` also finds below.
(enum_declaration
  name: (name) @name) @definition.class
(object_creation_expression
  [
    (qualified_name (name) @name)
    (name) @name
  ]) @reference.call
