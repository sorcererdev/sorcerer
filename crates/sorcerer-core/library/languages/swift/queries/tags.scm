; tree-sitter-swift's queries/tags.scm, with its method patterns rewritten (see SOURCES): a
; method is the function, initializer or deinitializer itself, not the type around it.
(class_declaration
  name: (type_identifier) @name) @definition.class

; an extension names the type it extends, as a `user_type`
(class_declaration
  name: (user_type (type_identifier) @name)) @definition.class

(protocol_declaration
  name: (type_identifier) @name) @definition.interface

(class_body
  [
    (function_declaration
      name: (simple_identifier) @name) @definition.method
    (init_declaration "init" @name) @definition.method
    (deinit_declaration "deinit" @name) @definition.method
  ])

(enum_class_body
  [
    (function_declaration
      name: (simple_identifier) @name) @definition.method
    (init_declaration "init" @name) @definition.method
    (deinit_declaration "deinit" @name) @definition.method
  ])

(source_file
  (function_declaration
    name: (simple_identifier) @name) @definition.function)
