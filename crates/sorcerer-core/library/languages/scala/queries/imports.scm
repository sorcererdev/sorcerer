; What a file imports, for the "end of imports" anchor: only @import.path is captured, never a
; @name or a definition, so the file's units are unchanged. The whole `import` is captured: the
; grammar writes its path as separate words, so there is no one node for conjure to read.
(import_declaration) @import.path
