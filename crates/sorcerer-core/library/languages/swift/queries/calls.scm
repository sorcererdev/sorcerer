; Sorcerer's own (not vendored): the calls tags.scm does not tag. The whole call is the call: a
; plain call `f(…)`, a method call `a.f(…)`, and a type's initializer `Booking(…)`, which Swift
; writes as a plain call.
(call_expression
  (simple_identifier) @name) @reference.call
(call_expression
  (navigation_expression
    suffix: (navigation_suffix
      suffix: (simple_identifier) @name))) @reference.call
