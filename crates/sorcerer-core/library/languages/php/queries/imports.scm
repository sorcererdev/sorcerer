; What a file requires or uses, for conjure's related files and spellbook's "end of imports"
; anchor: only @import.path is captured, never a @name or a definition, so the file's units are
; unchanged. `require 'x.php'` and `require __DIR__ . '/x.php'` name a file; `use A\B;` names a
; namespace, which conjure does not follow (no file is called `A\B`).
(require_expression [(string (string_content) @import.path) (encapsed_string (string_content) @import.path) (binary_expression right: (string (string_content) @import.path))])
(require_once_expression [(string (string_content) @import.path) (encapsed_string (string_content) @import.path) (binary_expression right: (string (string_content) @import.path))])
(include_expression [(string (string_content) @import.path) (encapsed_string (string_content) @import.path) (binary_expression right: (string (string_content) @import.path))])
(include_once_expression [(string (string_content) @import.path) (encapsed_string (string_content) @import.path) (binary_expression right: (string (string_content) @import.path))])
(namespace_use_declaration (namespace_use_clause [(qualified_name) (name)] @import.path))
