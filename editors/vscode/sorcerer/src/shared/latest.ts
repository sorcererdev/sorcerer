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

// answerOfNewest is what an ask gives back: its own answer while no later ask was made, else
// what the later ask draws, once it has (`newest`). `answer` is only called when nothing
// overtook the ask, so an old answer is never drawn. An answer that was overtaken is not a
// failure: the caller goes on with the newer one.
//
// Example: a check run asks for the status after step 1; a save asks too, and its ticket is
// newer. The run's answer is dropped and the run gets the save's answer, so it goes on to step 2.
export async function answerOfNewest<T>(latest: Latest, ticket: number, answer: () => T | undefined, newest: () => Promise<T | undefined>): Promise<T | undefined> {
  return latest.isNewest(ticket) ? answer() : newest();
}
