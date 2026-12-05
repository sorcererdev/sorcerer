; Functions
; top level function with type annotation and doc comment
; sorcerer: only a doc comment (`{-| … -}`) joins the function, and line comments may sit between
; the annotation and the declaration. Several `@function.outer` in one match are one run, so the
; unit's span starts at the doc comment. Some node other than the module line comes just before
; the doc comment (an import, a declaration, a comment): one right after `module … exposing` is
; the module's doc, not the function's.
([
  (import_clause)
  (value_declaration)
  (type_declaration)
  (type_alias_declaration)
  (port_annotation)
  (infix_declaration)
  (block_comment)
  (line_comment)
]
  .
  (block_comment) @function.outer @_doc
  .
  (type_annotation)
  .
  (line_comment)*
  .
  (value_declaration
    body: (_)? @function.inner) @function.outer
  (#match? @_doc "^\\{-\\|"))

; top level function with type annotation
((module_declaration)
  (type_annotation) @function.outer
  .
  (line_comment)*
  .
  (value_declaration
    body: (_)? @function.inner) @function.outer)

; top level function without type annotation
((module_declaration)
  (value_declaration
    body: (_)? @function.inner) @function.outer)

; Comments
[
  (block_comment)
  (line_comment)
] @comment.outer

; Conditionals
(if_else_expr
  exprList: (_)
  exprList: (_) @conditional.inner) @conditional.outer

(case_of_expr
  branch: (case_of_branch) @conditional.inner) @conditional.outer

; Parameters
; type annotations
(type_expression
  (arrow) @parameter.outer
  .
  (type_ref) @parameter.inner @parameter.outer)

(type_expression
  .
  (type_ref) @parameter.inner @parameter.outer
  .
  (arrow)? @parameter.outer)

; list items
(list_expr
  "," @parameter.outer
  .
  exprList: (_) @parameter.inner @parameter.outer)

(list_expr
  .
  exprList: (_) @parameter.inner @parameter.outer
  .
  ","? @parameter.outer)

; tuple items
(tuple_expr
  "," @parameter.outer
  .
  expr: (_) @parameter.inner @parameter.outer)

(tuple_expr
  .
  expr: (_) @parameter.inner @parameter.outer
  .
  ","? @parameter.outer)

; sorcerer: a type's doc comment is part of it, as a function's is (and, as there, not the
; module's doc comment right after the module line)
([
  (import_clause)
  (value_declaration)
  (type_declaration)
  (type_alias_declaration)
  (port_annotation)
  (infix_declaration)
  (block_comment)
  (line_comment)
]
  .
  (block_comment) @class.outer @_doc
  .
  [
    (type_declaration)
    (type_alias_declaration)
  ] @class.outer
  (#match? @_doc "^\\{-\\|"))

; sorcerer: every unit kind has a body capture, or it would read as an empty stub.
(type_declaration
  unionVariant: (_) @class.inner) @class.outer

(type_alias_declaration
  typeExpression: (_) @class.inner) @class.outer
