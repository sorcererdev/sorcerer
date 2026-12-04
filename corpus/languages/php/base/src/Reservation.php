<?php

declare(strict_types=1);

namespace Booking;

/** A table held for the night. */
final class Reservation
{
    public function __construct(private int $table)
    {
    }

    public function isFor(int $other): bool
    {
        return $this->table === $other;
    }
}
