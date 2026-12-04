; Sorcerer's own (not vendored): the line that heads a Scala file, so `end of imports` in a file
; without imports comes after `package a.b` (`@preamble`). A `package a { … }` block holds the
; file and is no preamble.
(package_clause
  !body) @preamble
