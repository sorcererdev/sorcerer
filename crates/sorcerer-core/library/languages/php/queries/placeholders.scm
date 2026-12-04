; Sorcerer's own (not vendored): what stands for a body not written yet, so a body holding only
; these (and comments) is still empty. Read by core's facts (`@placeholder`).
(expression_statement
  (throw_expression
    (object_creation_expression
      [
        (name) @_class
        (qualified_name (name) @_class)
      ]))
  (#any-of? @_class "LogicException" "BadMethodCallException")) @placeholder
