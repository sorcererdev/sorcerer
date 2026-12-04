; Sorcerer's own (not vendored): the bracketed list spellbook's anchors put an item into.
; `parameters in F` is a function's @parameters; the items are textobjects.scm's
; @parameter.inner. A call has no list node of its own in this grammar (its arguments are
; children of the call), so `call C` is not available and there is no @arguments.
(function_declaration (parameters) @parameters)
