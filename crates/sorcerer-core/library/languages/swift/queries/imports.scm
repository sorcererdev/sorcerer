; What a file imports, for spellbook's "end of imports" anchor: only @import.path is captured,
; never a @name or a definition, so the file's units are unchanged. A Swift `import` names a
; module (a package target), not a file, so conjure has no `[imports]` table to resolve it.
(import_declaration (identifier) @import.path)
