; Sorcerer's own (the grammar ships no tags.scm). A function is one unit per equation: a function
; written in three equations is three units of one name. Only top-level declarations and the
; methods of a class or instance are units, never a `where` or `let` binding.
(declarations
  (function
    name: (variable) @name) @definition.function)

; `x = …` with no arguments is a function-like value
(declarations
  (bind
    name: (variable) @name) @definition.function)

(class_declarations
  (function
    name: (variable) @name) @definition.method)

(instance_declarations
  (function
    name: (variable) @name) @definition.method)

(instance_declarations
  (bind
    name: (variable) @name) @definition.method)

(data_type
  name: (name) @name) @definition.type

(newtype
  name: (name) @name) @definition.type

(type_synonym
  name: (name) @name) @definition.type

(class
  name: (name) @name) @definition.class

; `instance Bookable Booking` is named `Bookable Booking`
(instance
  name: (name) @name
  patterns: (type_patterns
    .
    (_) @name)) @definition.instance
