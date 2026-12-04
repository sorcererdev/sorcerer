; Sorcerer's own (not vendored): the bracketed lists spellbook's anchors put an item into.
; `parameters in F` is a function's @parameters; `call C` puts an argument into the call's
; @arguments. The items are textobjects.scm's @parameter.inner inside the list.
(function_declaration parameters: (parameters) @parameters)
(function_definition parameters: (parameters) @parameters)
(function_call arguments: (arguments) @arguments)
