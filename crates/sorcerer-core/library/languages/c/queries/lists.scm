; Sorcerer's own (not vendored): the bracketed lists spellbook's anchors put an item into.
; `parameters in F` is a function's @parameters (a plain, a pointer-returning or a
; pointer-to-pointer-returning one); `call C` puts an argument into the call's @arguments. The
; items are textobjects.scm's @parameter.inner.
(function_definition
  declarator: (function_declarator parameters: (parameter_list) @parameters))
(function_definition
  declarator: (pointer_declarator
    declarator: (function_declarator parameters: (parameter_list) @parameters)))
(function_definition
  declarator: (pointer_declarator
    declarator: (pointer_declarator
      declarator: (function_declarator parameters: (parameter_list) @parameters))))
(call_expression arguments: (argument_list) @arguments)
