; Sorcerer's own (not vendored): a call, for `call NAME` anchors and conjure's retry check. In
; this grammar a call's argument list is inside its `call_suffix`, not directly inside the
; `call_expression`; the engine reads the list the call owns wherever it sits inside it, so the
; whole `call_expression` is the call. `call repo.save` and `call save` both match.
(call_expression
  (simple_identifier) @name) @reference.call
(call_expression
  (navigation_expression
    (navigation_suffix
      (simple_identifier) @name))) @reference.call
