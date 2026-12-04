<?php

declare(strict_types=1);

namespace Booking;

require_once __DIR__ . '/Reservation.php';

final class CloseTable
{
    /** @param Reservation[] $bookings */
    public function closeTable(array $bookings, int $table): array
    {
        throw new \LogicException('not implemented');
    }

    public static function isOpen(?Reservation $booking): bool
    {
        return $booking !== null;
    }
}
