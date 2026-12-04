; Modules
;--------

(module_definition
  (module_binding (module_name) @name) @definition.module)

(module_type_definition (module_type_name) @name) @definition.interface

; Classes
;--------

[
  (class_definition
    (class_binding (class_name) @name) @definition.class)
  (class_type_definition
    (class_type_binding (class_type_name) @name) @definition.class)
]

(method_definition (method_name) @name) @definition.method

(method_invocation (method_name) @name) @reference.call

; Types
;------

(type_definition
  (type_binding
    name: [
      (type_constructor) @name
      (type_constructor_path (type_constructor) @name)
    ]) @definition.type)

; Functions
;----------

; a let binding at the top of a file or of a `struct … end`; a `let … in` inside a body is not a unit
(compilation_unit
  (value_definition
    (let_binding pattern: (value_name) @name) @definition.function))

(structure
  (value_definition
    (let_binding pattern: (value_name) @name) @definition.function))

(external (value_name) @name) @definition.function

(application_expression
  function: (value_path (value_name) @name)) @reference.call
