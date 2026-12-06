// The generators applied lately in a workspace, first in the window's list (no editor code, so
// node's test runner covers it). The memory is a sort order only, as sorcerer.nvim's
// `recent.json` is: a generator the project no longer has is not listed, and no name is ever
// dropped from it.

// recentFirst is the project's generators with the recent ones first, in the order they were
// last applied, then the others in the pack's order.
// Example: generators command, query, crud with recent ['crud', 'gone'] give crud, command, query.
export function recentFirst<T extends { id: string }>(generators: readonly T[], recent: readonly string[]): T[] {
  const lately = recent.flatMap(id => generators.filter(generator => generator.id === id));
  return [...lately, ...generators.filter(generator => !recent.includes(generator.id))];
}

// remembered is the recent list once the generator `id` was applied: that id first, every other
// one after it in its order. There is no cap on its length.
// Example: remembered(['a', 'b', 'c'], 'b') is ['b', 'a', 'c'].
export function remembered(recent: readonly string[], id: string): string[] {
  return [id, ...recent.filter(each => each !== id)];
}
