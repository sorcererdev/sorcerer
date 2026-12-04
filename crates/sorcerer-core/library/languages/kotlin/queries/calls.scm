; Sorcerer's own (not vendored): a call, for `call NAME` anchors. In this grammar a call's
; argument list is inside its `call_suffix`, not directly inside the `call_expression`, and an
; anchor reads the list from the call's own children, so the call is marked at its
; `call_suffix` (the `(…)` that follows the name), with the name from the node before it.
(call_expression
  (simple_identifier) @name
  (call_suffix) @reference.call)
(call_expression
  (navigation_expression
    (navigation_suffix
      (simple_identifier) @name))
  (call_suffix) @reference.call)
