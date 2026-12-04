<?php

declare(strict_types=1);

namespace Booking\Tests;

use Booking\CloseTable;
use Booking\Reservation;
use PHPUnit\Framework\TestCase;

final class CloseTableTest extends TestCase
{
    public function testKeepsTheOtherTables(): void
    {
        $kept = (new CloseTable())->closeTable([new Reservation(1)], 2);
        $this->assertTrue($kept[0]->isFor(1));
    }
}
