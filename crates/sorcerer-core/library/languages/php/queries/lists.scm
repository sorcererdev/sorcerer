; Sorcerer's own (not vendored): the bracketed lists spellbook's anchors put an item into.
; `parameters in F` is a function's or method's @parameters; `call C` puts an argument into the
; call's @arguments (a function, method, static or `new X(…)` call). The items are
; textobjects.scm's @parameter.inner inside the list.
(function_definition parameters: (formal_parameters) @parameters)
(method_declaration parameters: (formal_parameters) @parameters)
(function_call_expression arguments: (arguments) @arguments)
(member_call_expression arguments: (arguments) @arguments)
(scoped_call_expression arguments: (arguments) @arguments)
(object_creation_expression (arguments) @arguments)
