; Sorcerer's own (not vendored): the bracketed lists spellbook's anchors put an item into.
; `parameters in F` is a function's or secondary constructor's @parameters; `call C` puts an
; argument into the call's @arguments. The items are textobjects.scm's @parameter.inner inside
; the list.
(function_declaration (function_value_parameters) @parameters)
(secondary_constructor (function_value_parameters) @parameters)
(call_suffix (value_arguments) @arguments)
