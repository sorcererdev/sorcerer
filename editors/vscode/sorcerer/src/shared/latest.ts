// Latest hands out tickets for questions asked of a server, so that only the newest answer counts.
// A person who saves twice in a row asks twice; the first answer may come back after the second
// and must not draw over it.
//
// Example: `a = latest.ask(); b = latest.ask()` makes `isNewest(a)` false and `isNewest(b)` true.
export class Latest {
  private newest = 0;

  // ask takes the next ticket, which makes every earlier ticket old.
  ask(): number {
    this.newest += 1;
    return this.newest;
  }

  // isNewest says whether no ask has been made since this ticket was taken.
  isNewest(ticket: number): boolean {
    return ticket === this.newest;
  }
}
