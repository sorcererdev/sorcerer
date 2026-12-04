; What a file includes, for conjure's related files and spellbook's "end of imports" anchor: only
; @import.path is captured, never a @name or a definition, so the file's units are unchanged.
; `#include "x.h"` names a file; a system `#include <x.h>` is not captured.
(preproc_include path: (string_literal (string_content) @import.path))
