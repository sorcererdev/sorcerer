// *Keep this task*: the server asks the editor, with `sorcerer/save { uris }`, to save the
// files a task wrote (lackey never saves by itself). No editor code here, so node's test runner
// covers it; extension.ts hands it the open documents.

// A document that can be saved: what vscode.TextDocument has of it.
export interface Savable {
  uri: { toString(): string };
  save(): PromiseLike<boolean>;
}

// parseSave reads `{ uris }`: the files to save. Anything that is not a list of texts is none.
export function parseSave(params: unknown): string[] {
  const uris = (params as { uris?: unknown } | null | undefined)?.uris;
  return Array.isArray(uris) ? uris.filter((uri): uri is string => typeof uri === 'string') : [];
}

// saveListed saves each open document whose uri is listed (spelled as `spell` spells a uri) and
// no other; a listed file that is not open is already on the disk or lost, and is left alone.
// It answers how many it saved.
export async function saveListed(uris: string[], documents: readonly Savable[], spell: (uri: string) => string): Promise<number> {
  const wanted = new Set(uris.map(spell));
  const listed = documents.filter(document => wanted.has(document.uri.toString()));
  const saved = await Promise.all(listed.map(document => document.save()));
  return saved.filter(Boolean).length;
}
