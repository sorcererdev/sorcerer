; Sorcerer's own (not vendored): the lines that head a PHP file, so `end of imports` in a file
; without `use` or `require` comes after `<?php`, `declare(strict_types=1);` and `namespace A;`
; (`@preamble`). A `namespace A { … }` with a body is not one.
(php_tag) @preamble
(declare_statement) @preamble
(namespace_definition !body) @preamble
