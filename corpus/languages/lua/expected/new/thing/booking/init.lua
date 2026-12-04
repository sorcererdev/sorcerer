-- spellbook:region modules (from booking/*.lua; edit .sorcerer/spellbook/regions.toml, not this block)
local audit = require("booking.audit")
local close_table = require("booking.close_table")
local models = require("booking.models")
-- spellbook:end modules

return { close_table = close_table, models = models }
