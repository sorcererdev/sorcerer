; Sorcerer's own (not vendored): the bracketed list spellbook's anchors put an item into.
; `call C` puts an argument into the call's @arguments, the `( … )` of its `arguments` (its
; parent is the call, calls.scm's `argument_part`). The items are textobjects.scm's
; @parameter.inner. A function's parameters are not here: the signature is a sibling of the
; function's body, which is the unit, so `parameters in F` is not available.
(argument_part (arguments) @arguments)
