; Sorcerer's own (not vendored): the bracketed list spellbook's anchors put an item into.
; `call C` puts an argument into the call's @arguments, the `( … )` of its `value_arguments`;
; the items are textobjects.scm's @parameter.inner (one `value_argument`). A function's
; parameters have no list node of their own in this grammar (the `parameter`s are children of
; the function), so `parameters in F` is not available and there is no @parameters.
(call_suffix (value_arguments) @arguments)
