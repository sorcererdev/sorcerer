; Sorcerer's own (not vendored): what stands for a body not written yet, so a body holding only
; these (and comments) is still empty (`@placeholder`): a `@panic` whose message starts `hole `
; or `not implemented`, and `unreachable`.
(expression_statement
  (builtin_function
    (builtin_identifier) @_callee
    (arguments . (string (string_content) @_message) .))
  (#eq? @_callee "@panic")
  (#match? @_message "^(hole |not implemented)")) @placeholder
(expression_statement "unreachable") @placeholder
