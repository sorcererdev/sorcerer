; Method definitions

[
  (method
    name: (_) @name) @definition.method
  (singleton_method
    name: (_) @name) @definition.method
]

(alias
  name: (_) @name) @definition.method

(setter
  (identifier) @ignore)

; Class definitions

[
  (class
    name: [
      (constant) @name
      (scope_resolution
        name: (_) @name)
    ]) @definition.class
  (singleton_class
    value: [
      (constant) @name
      (scope_resolution
        name: (_) @name)
    ]) @definition.class
]

; Module definitions

(
  (module
    name: [
      (constant) @name
      (scope_resolution
        name: (_) @name)
    ]) @definition.module
)

; Calls

(call method: (identifier) @name) @reference.call
