import {
  attachedMarks, dependentVowels, flags, hidden, joiningLeft, joiningRight, letters, marks,
  scriptRuns, scriptSets, scriptStarts, transparent, viramas,
} from './promptUnicode.ts';

// Mirrors crates/bruhs-models/src/logic/app_link/joiners.rs. Context characters
// must stay in the draft, so a kept joiner keeps the same neighbours.
function lastAtOrBelow(sorted: readonly number[], value: number): number {
  let low = 0;
  let high = sorted.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if (sorted[middle]! <= value) low = middle + 1;
    else high = middle;
  }
  return low;
}

const commonOrInheritedSets = 2;
const within = (bounds: readonly number[], c: string | undefined) =>
  c !== undefined && lastAtOrBelow(bounds, c.codePointAt(0)!) % 2 === 1;
const visible = (c: string) => !hidden.test(c);
const letter = (c: string | undefined) => c !== undefined && within(letters, c) && visible(c);

function singleScript(context: readonly string[]): boolean {
  let shared: number[] | undefined;
  for (const c of context) {
    const index = scriptRuns[lastAtOrBelow(scriptStarts, c.codePointAt(0)!) - 1]!;
    if (index < commonOrInheritedSets) continue;
    const set = scriptSets[index]!;
    shared = shared ? shared.filter((s) => set.includes(s)) : [...set];
    if (!shared.length) return false;
  }
  return true;
}

function skipBack(text: readonly string[], end: number, skip: (c: string) => boolean): number {
  while (end > 0 && visible(text[end - 1]!) && skip(text[end - 1]!)) end -= 1;
  return end;
}

function skipForward(text: readonly string[], start: number, skip: (c: string) => boolean): number {
  while (start < text.length && visible(text[start]!) && skip(text[start]!)) start += 1;
  return start;
}

function conjunctStart(text: readonly string[], end: number): number | undefined {
  const base = (afterMarks: number) => {
    const at = skipBack(text, afterMarks, (c) => within(marks, c)) - 1;
    return at >= 0 && letter(text[at]) ? at : undefined;
  };
  const run = skipBack(text, end, (c) => within(attachedMarks, c));
  if (text.slice(run, end).some((c) => within(viramas, c))) {
    const start = base(run);
    if (start !== undefined) return start;
  }
  const virama = text[run - 1];
  return virama !== undefined && visible(virama) && within(viramas, virama) ? base(run - 1) : undefined;
}

export function keepsNonJoiner(text: readonly string[], at: number): boolean {
  const start = skipBack(text, at, (c) => within(transparent, c)) - 1;
  const right = text[at + 1];
  if (start >= 0 && within(joiningLeft, text[start]) && visible(text[start]!)
    && right !== undefined && within(joiningRight, right) && visible(right)
    && singleScript(text.slice(start, at + 2))) return true;
  const conjunct = conjunctStart(text, at);
  if (conjunct === undefined) return false;
  const end = skipForward(text, at + 1, (c) => within(attachedMarks, c));
  return letter(text[end]) && singleScript(text.slice(conjunct, end + 1));
}

export function keepsJoiner(text: readonly string[], at: number): boolean {
  const next = text[at + 1];
  const conjunct = conjunctStart(text, at);
  if (conjunct !== undefined && (next === undefined || (
    (next === '\t' || next === '\n' || visible(next)) && !within(dependentVowels, next)
  )) && singleScript(text.slice(conjunct, at + 2))) return true;
  if (at === 0) return false;
  const context = text.slice(at - 1, at + 3);
  return context.length === 4 && letter(context[0]) && visible(context[2]!)
    && within(viramas, context[2]) && letter(context[3]) && singleScript(context);
}

export function rgiFlagLength(text: readonly string[], at: number): number {
  for (const flag of flags) {
    const sequence = [...flag];
    if (sequence.every((c, offset) => text[at + offset] === c)) return sequence.length;
  }
  return 0;
}
