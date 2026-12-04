; Sorcerer's own (not vendored): the bracketed lists spellbook's anchors put an item into.
; `parameters in F` is a def's @parameters; `call C` puts an argument into the call's
; @arguments (a call's or a `new X(…)`'s). The items are textobjects.scm's @parameter.inner
; inside the list.
(function_definition parameters: (parameters) @parameters)
(function_declaration parameters: (parameters) @parameters)
(call_expression arguments: (arguments) @arguments)
(instance_expression arguments: (arguments) @arguments)
