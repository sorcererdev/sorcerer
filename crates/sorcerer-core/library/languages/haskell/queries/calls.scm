; Sorcerer's own (not vendored): a function applied to its arguments is a call, the whole
; application (`f a b` is one call, not two nested ones); a bare use of a name is not.
(apply
  function: (variable) @name) @reference.call

(apply
  function: (constructor) @name) @reference.call

(apply
  function: (qualified
    (variable) @name)) @reference.call
