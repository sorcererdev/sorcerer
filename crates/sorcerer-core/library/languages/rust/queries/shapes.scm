; The shape of a file's types, for spellbook's domain model: structs and enums, their fields
; with their type text, and the methods of their inherent impls. Spellbook keeps only what sits at
; the file's top level: anything inside a `@shape.nested` node is dropped.

; types

(struct_item
  (visibility_modifier)? @shape.public
  name: (type_identifier) @shape.name
  type_parameters: (type_parameters)? @shape.generics) @shape.type

(enum_item
  (visibility_modifier)? @shape.public
  name: (type_identifier) @shape.name
  type_parameters: (type_parameters)? @shape.generics
  body: (enum_variant_list) @shape.variants) @shape.type

(enum_variant
  name: (identifier) @shape.variant.name
  body: (_)? @shape.variant.data) @shape.variant

; fields: named, then by position (a tuple struct's), each with its visibility when one is written

(field_declaration
  (visibility_modifier)? @field.public
  name: (field_identifier) @field.name
  type: (_) @field.type) @field

(ordered_field_declaration_list
  type: (_) @field.type @field)

; a field by position has no node of its own: its visibility is the sibling just before its type
(ordered_field_declaration_list
  (visibility_modifier) @field.public
  .
  type: (_) @field.type @field)

; methods: functions in an impl that implements no trait and declares no generics

(impl_item
  !trait
  !type_parameters
  type: (type_identifier) @method.of
  body: (declaration_list
    (function_item
      (visibility_modifier)? @method.public
      name: (identifier) @method.name
      type_parameters: (type_parameters)? @method.generics
      return_type: (_)? @method.returns) @method))

(function_item
  parameters: (parameters
    (self_parameter) @method.receiver))

; `self: &mut Self` is a receiver written with its type
(function_item
  parameters: (parameters
    (parameter
      pattern: (self)) @method.receiver))

; parameters: a name, or `mut name` (the name alone is kept), or any other pattern as written

(parameter
  pattern: (identifier) @param.name
  type: (_) @param.type) @param

(parameter
  pattern: (mut_pattern (identifier) @param.name)
  type: (_) @param.type) @param

(parameter
  pattern: [
    (tuple_pattern)
    (tuple_struct_pattern)
    (struct_pattern)
    (slice_pattern)
    (reference_pattern)
    (ref_pattern)
  ] @param.name
  type: (_) @param.type) @param

; what is not at the top level: a module's items and a function's body

(mod_item
  body: (declaration_list) @shape.nested)

(function_item
  body: (block) @shape.nested)
