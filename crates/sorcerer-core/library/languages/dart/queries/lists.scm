; Sorcerer's own (not vendored): the bracketed list spellbook's anchors put an item into.
; `call C` puts an argument into the call's @arguments, the `( … )` of its `arguments` (its
; parent is the call, calls.scm's `argument_part`). The items are textobjects.scm's
; @parameter.inner. A function's parameters are its signature's `formal_parameter_list`, inside
; the unit (its signature and body): `parameters in F`.
(argument_part (arguments) @arguments)

(function_signature
  (formal_parameter_list) @parameters)

(setter_signature
  (formal_parameter_list) @parameters)

(constructor_signature
  (formal_parameter_list) @parameters)

(factory_constructor_signature
  (formal_parameter_list) @parameters)
