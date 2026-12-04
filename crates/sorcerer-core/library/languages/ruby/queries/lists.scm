; Sorcerer's own (not vendored): the bracketed lists spellbook's anchors put an item into.
; `parameters in F` is a method's @parameters; `call C` puts an argument into the call's
; @arguments. The items are textobjects.scm's @parameter.inner inside the list. A method written
; without parameters has no list to put one into.
(method parameters: (method_parameters) @parameters)
(singleton_method parameters: (method_parameters) @parameters)
(call arguments: (argument_list) @arguments)
