(class_specifier name: (type_identifier) @name body: (_)) @definition.class

(struct_specifier name: (type_identifier) @name body: (_)) @definition.class

(union_specifier name: (type_identifier) @name body: (_)) @definition.class

(enum_specifier name: (type_identifier) @name body: (_)) @definition.type

(alias_declaration name: (type_identifier) @name) @definition.type

(function_definition
  declarator: (function_declarator declarator: [(identifier) (field_identifier) (destructor_name) (operator_name)] @name)
  body: (compound_statement)) @definition.function

(function_definition
  declarator: (pointer_declarator declarator: (function_declarator declarator: [(identifier) (field_identifier) (destructor_name) (operator_name)] @name))
  body: (compound_statement)) @definition.function

(function_definition
  declarator: (reference_declarator (function_declarator declarator: [(identifier) (field_identifier) (destructor_name) (operator_name)] @name))
  body: (compound_statement)) @definition.function

(function_definition
  declarator: (function_declarator declarator: (qualified_identifier) @name)
  body: (compound_statement)) @definition.method

(function_definition
  declarator: (pointer_declarator declarator: (function_declarator declarator: (qualified_identifier) @name))
  body: (compound_statement)) @definition.method

(function_definition
  declarator: (reference_declarator (function_declarator declarator: (qualified_identifier) @name))
  body: (compound_statement)) @definition.method

(type_definition
  type: [
    (primitive_type)
    (sized_type_specifier)
    (type_identifier)
    (class_specifier !body)
    (struct_specifier !body)
    (union_specifier !body)
    (enum_specifier !body)
  ]
  declarator: (type_identifier) @name) @definition.type

(type_definition
  type: [(class_specifier !name) (struct_specifier !name) (union_specifier !name)]
  declarator: (type_identifier) @name) @definition.class

(type_definition
  type: (enum_specifier !name)
  declarator: (type_identifier) @name) @definition.type
