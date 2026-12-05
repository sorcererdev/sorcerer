// What to do with the answer of the server's `spellbook.testsFor` (no editor code, so node's
// test runner covers it): which place to open, which to ask about, or which path is a new file.

// A place the code or its tests live: a file and a line in it, counted from 0.
export interface Place {
  uri: string;
  line: number;
  label: string;
}

// The answer: places, the URI of a file to create when no counterpart exists yet (a `file://`
// URI, as the server sends every place), or `stop`, a sentence.
export interface TestsForAnswer {
  places?: Place[];
  missing?: string;
  stop?: string;
}

// What the extension does next.
export type PlacesAction =
  | { kind: 'say'; text: string }
  | { kind: 'nothing' }
  | { kind: 'pick'; places: Place[] }
  | { kind: 'create'; uri: string };

// placesAction is what to do with an answer. With exactly one place the server has already
// opened it, so nothing is left to do; with several the person picks one; with a `missing` URI
// and no place, the file does not exist yet and opens as a new unsaved document.
//
// Example: two places (`tests/a.ext`, `tests/b.ext`) give a pick; none and
// `missing: file:///w/src/a_test.ext` give a create of that URI.
export function placesAction(answer: TestsForAnswer): PlacesAction {
  if (answer.stop) return { kind: 'say', text: answer.stop };
  const places = answer.places ?? [];
  if (places.length > 1) return { kind: 'pick', places };
  if (places.length === 1) return { kind: 'nothing' };
  if (answer.missing) return { kind: 'create', uri: answer.missing };
  return { kind: 'nothing' };
}
