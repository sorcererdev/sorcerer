(file
  (value_declaration
    (function_declaration_left
      .
      (lower_case_identifier) @name)) @definition.function)

(function_call_expr
  target: (value_expr
    name: (value_qid
      (lower_case_identifier) @name .))) @reference.call

(function_call_expr
  target: (value_expr
    name: (value_qid
      (upper_case_identifier) @name .))) @reference.call

(type_declaration
  name: (upper_case_identifier) @name) @definition.type

(type_alias_declaration
  name: (upper_case_identifier) @name) @definition.type

(type_ref
  (upper_case_qid
    (upper_case_identifier) @name)) @reference.type
