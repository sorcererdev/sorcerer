<?php

declare(strict_types=1);

namespace Booking;

/** Audit. */
final class Audit
{
    public static function todo_helper(mixed $value): void
    {
        $limit = null /* hole limit: the largest value allowed */;
        throw new \LogicException("hole body: what the helper does with value under limit");
    }
}
