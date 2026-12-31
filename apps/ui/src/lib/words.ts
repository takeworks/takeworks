// Spoken words of a video on its timeline: grouping into sentences, active-word lookup, and formatting cut durations.
import { indexOf } from "./captions"
import { FPS } from "./timeline"

export interface CutSpan { start: number; end: number }
export interface WordFix { media: string; at: number; was: string; text: string }
export interface SpokenWord { text: string; item: string; media: string; file_at: number; start: number; end: number; filler: boolean }
export interface Silence { start: number; end: number; cut_start: number; cut_end: number }
export interface CutOut { before: string; at: number; from: number; to: number; words: string[] }
export interface WordsView {
  drawn: boolean
  files: number
  missing: number
  can_listen: boolean
  words: SpokenWord[]
  silences: Silence[]
  cut_out: CutOut[]
}

export type Entry =
  | { kind: "word"; index: number; word: SpokenWord }
  | { kind: "silence"; silence: Silence }
  | { kind: "cut"; cut: CutOut }

export interface SentenceGroup {
  start: number
  end: number
  firstWord: number
  lastWord: number
  entries: Entry[]
}

/** A pause at least this long (0.6 s) starts a new sentence block. */
const PAUSE = 18
/** A short breath (0.2 s) before a capitalised word splits unpunctuated speech. */
const BREATH = 6

const endsSentence = (text: string) => /[.?!…。？！]["”’')]*$/.test(text)
const isCapital = (text: string) => {
  const bare = text.replace(/^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$/gu, "")
  if (!bare) return false
  const first = bare[0]!
  return first !== first.toLowerCase() && (bare.length === 1 || bare.slice(1) !== bare.slice(1).toUpperCase())
}

/** Finds the index of the word being said at this timeline picture, or -1. */
export const activeWordAt = (words: SpokenWord[], picture: number) =>
  indexOf(words, picture, (w) => w.start, (w) => w.end)

/** Formats a picture count as concise seconds, e.g. `0.8s` or `3.4s`. */
export const cutSeconds = (frames: number) => `${(frames / FPS).toFixed(1)}s`

/** Accent- and case-insensitive folding for search, including Vietnamese `đ`/`Đ`. */
export const foldText = (s: string) =>
  s.normalize("NFD").replace(/[\u0300-\u036f]/g, "").replace(/[đĐ]/g, "d").toLowerCase()

export interface WordMatch { startIdx: number; endIdx: number }

/** Finds every single-word or multi-word match of `query` in `words`, ignoring accents and case. */
export function findMatches(words: SpokenWord[], query: string): WordMatch[] {
  const terms = foldText(query).trim().split(/\s+/).filter(Boolean)
  if (!terms.length || !words.length) return []
  const folded = words.map((w) => foldText(w.text))
  const matches: WordMatch[] = []
  const last = words.length - terms.length
  for (let i = 0; i <= last; i++) {
    let ok = true
    for (let k = 0; k < terms.length; k++) {
      if (!folded[i + k]!.includes(terms[k]!)) { ok = false; break }
    }
    if (ok) matches.push({ startIdx: i, endIdx: i + terms.length - 1 })
  }
  return matches
}

const OUTER = /^([^\p{L}\p{N}]*)([\p{L}\p{N}](?:.*[\p{L}\p{N}])?)([^\p{L}\p{N}]*)$/u

/** Splits a token into leading punctuation, core letters/digits, and trailing punctuation. */
function splitOuter(s: string): [string, string, string] {
  const m = OUTER.exec(s)
  return m ? [m[1] ?? "", m[2] ?? s, m[3] ?? ""] : ["", s, ""]
}

const bareWord = (s: string) => splitOuter(s)[1].toLowerCase()
const startsUpper = (s: string) => !!s && s[0] !== s[0]!.toLowerCase()

/** Applies the spelling change `was -> text` onto another occurrence `target`, preserving its outer punctuation. */
export function replaceOccurrence(target: string, was: string, text: string): string {
  const [lead, core, trail] = splitOuter(target)
  const [, oldCore] = splitOuter(was)
  const [, newCore] = splitOuter(text)
  const body = newCore || text
  const cased = startsUpper(core) && !startsUpper(oldCore) && !startsUpper(body)
    ? body[0]!.toUpperCase() + body.slice(1)
    : body
  return `${lead}${cased}${trail}`
}

/** Finds every other unique `(media, file_at)` occurrence in `words` heard the same way as `edited.was`. */
export function otherOccurrences(
  words: SpokenWord[],
  edited: { media: string; file_at: number; was: string; text: string },
): WordFix[] {
  const want = bareWord(edited.was)
  if (!want) return []
  const seen = new Set<string>([`${edited.media}:${edited.file_at}`])
  const out: WordFix[] = []
  for (const w of words) {
    const key = `${w.media}:${w.file_at}`
    if (seen.has(key)) continue
    if (bareWord(w.text) !== want) continue
    const next = replaceOccurrence(w.text, edited.was, edited.text)
    if (next === w.text) continue
    seen.add(key)
    out.push({ media: w.media, at: w.file_at, was: w.text, text: next })
  }
  return out
}

/** Groups words, long silences, and cut-out stretches into readable sentences with timestamps. */
export function groupSentences(view: WordsView): SentenceGroup[] {
  const { words, silences, cut_out } = view
  if (!words.length && !cut_out.length && !silences.length) return []

  const groups: SentenceGroup[] = []
  let sIdx = 0, cIdx = 0
  let cur: SentenceGroup | null = null
  let wordCount = 0

  const flush = () => {
    if (cur && cur.entries.length) groups.push(cur)
    cur = null
    wordCount = 0
  }
  const ensure = (at: number): SentenceGroup => {
    cur ??= { start: at, end: at, firstWord: -1, lastWord: -1, entries: [] }
    return cur
  }

  for (let i = 0; i < words.length; i++) {
    const w = words[i]!, prev = words[i - 1]
    const gap = prev ? w.start - prev.end : 0
    const startsNew =
      !cur ||
      (prev && endsSentence(prev.text)) ||
      gap >= PAUSE ||
      (prev && prev.item !== w.item && gap > 0) ||
      (wordCount >= 8 && gap >= BREATH && isCapital(w.text)) ||
      wordCount >= 24

    // Any cut-out stretches sitting at or before this word stay attached cleanly.
    while (cIdx < cut_out.length && cut_out[cIdx]!.at <= w.start) {
      const cut = cut_out[cIdx++]!
      const g = ensure(cut.at)
      g.entries.push({ kind: "cut", cut })
      g.end = Math.max(g.end, cut.at)
    }

    // Long silences before this word.
    while (sIdx < silences.length && silences[sIdx]!.end <= w.start) {
      const silence = silences[sIdx++]!
      const g = ensure(silence.start)
      g.entries.push({ kind: "silence", silence })
      g.end = Math.max(g.end, silence.end)
    }

    if (startsNew) flush()
    const g = ensure(w.start)
    if (g.firstWord < 0) g.firstWord = i
    g.lastWord = i
    g.end = Math.max(g.end, w.end)
    g.entries.push({ kind: "word", index: i, word: w })
    wordCount++
  }

  // Any trailing cut-outs or trailing silences after the last word.
  while (cIdx < cut_out.length) {
    const cut = cut_out[cIdx++]!
    const g = ensure(cut.at)
    g.entries.push({ kind: "cut", cut })
    g.end = Math.max(g.end, cut.at)
  }
  while (sIdx < silences.length) {
    const silence = silences[sIdx++]!
    const g = ensure(silence.start)
    g.entries.push({ kind: "silence", silence })
    g.end = Math.max(g.end, silence.end)
  }
  flush()
  return groups
}
