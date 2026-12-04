; Sorcerer's own (not vendored): the bracketed lists spellbook's anchors put an item into.
; `parameters in F` is a function's or method's @parameters (a plain, a pointer-returning or a
; reference-returning one); `call C` puts an argument into the call's @arguments, `new X(…)`
; too. The items are textobjects.scm's @parameter.inner.
(function_definition
  declarator: (function_declarator parameters: (parameter_list) @parameters))
(function_definition
  declarator: (pointer_declarator declarator: (function_declarator parameters: (parameter_list) @parameters)))
(function_definition
  declarator: (reference_declarator (function_declarator parameters: (parameter_list) @parameters)))
(call_expression arguments: (argument_list) @arguments)
(new_expression arguments: (argument_list) @arguments)
