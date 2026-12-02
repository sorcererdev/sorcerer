; An attribute and the item it marks: the next sibling that is not another attribute or a
; comment, so stacked attributes and a comment between them all mark the item.
; (The quantifier also pairs the attribute with each attribute and comment in between; those are
; part of what it marks.)
((attribute_item) @annotation
  .
  [(attribute_item) (line_comment) (block_comment)]*
  .
  (_) @annotated)

; An inner attribute (`#![cfg(test)]`) and what holds it: the whole file, or the module, impl or
; block it is written in.
(_ (inner_attribute_item) @annotation) @annotated
