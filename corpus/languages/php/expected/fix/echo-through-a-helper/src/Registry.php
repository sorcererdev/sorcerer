<?php

declare(strict_types=1);

namespace Booking;

// spellbook:region modules (from src/*.php; edit .sorcerer/spellbook/regions.toml, not this block)
require_once __DIR__ . '/Audit.php';
require_once __DIR__ . '/CloseTable.php';
require_once __DIR__ . '/Reservation.php';
// spellbook:end modules

interface Registry
{
    public function all(): array;
}
