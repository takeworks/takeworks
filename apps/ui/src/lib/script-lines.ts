// The sentences of the script behind the ones that are heard. A changed one waits for a new take of the voice.
import { patch, read, work } from "./store"
import type { Video } from "./types"

/** Which sentence in the voice matches which sentence of the latest script. If the sentence counts differ (one was just added or removed), match by text, and -1 if no match is found. */
export function reflect(T: string[], L: string[]) {
  if (T.length === L.length) return T.map((_, i) => i)
  const M = T.map(() => -1)
  let j = 0, i0 = 0, j0 = 0
  const loop = (i: number, j: number) => { if (i - i0 === j - j0) for (let k = i0; k < i; k++) M[k] = j0 + k - i0 }
  T.forEach((t, i) => { const n = L.indexOf(t, j); if (n < 0) return; loop(i, n); M[i] = n; j = j0 = n + 1; i0 = i + 1 })
  loop(T.length, L.length)
  return M
}
/** Where a sentence is in the script now, also when others moved. -1: somebody else changed it. */
export const lineAt = (p: Video, n: number, origin: string) => (p.script[n] === origin ? n : p.script.indexOf(origin))
/** Changes a sentence, or removes it when nothing is left. Shows at once, and comes back if the server refuses. */
export async function saveLine(p: Video, j: number, s: string) {
  const L = [...p.script], old = { script: p.script, changed: p.changed }
  if (s) L[j] = s; else L.splice(j, 1)
  patch({ p: { ...p, script: L, changed: s ? [j] : [] } })
  if (await work("script", { script: L, base: p.script })) return true
  const q = read().p
  if (q?.id === p.id) patch({ p: { ...q, ...old } })
  return false
}
