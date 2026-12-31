// What somebody wrote or attached in a message box and did not send. It belongs to its video, or to the start screen, and waits there until they are back
export interface PendingPicture { k: number; file: File; url: string }
/** Text documents sent directly in the message. thu: the name of the folder containing it. */
export interface WaitingText { k: number; name: string; wording: string }
/** A song attached as the background music for this prompt or message. */
export interface PendingMusic { code: string; name: string; duration?: number; bpm?: number }
export interface Unsent { text: string; pictures: PendingPicture[]; files: WaitingText[]; music: PendingMusic | null; /** films waiting on the start screen, they go on the timeline of the new video */ clips?: File[] }

export const START = "start"
const EMPTY: Unsent = { text: "", pictures: [], files: [], music: null }, kept = new Map<string, Unsent>(), open = new Set<() => void>()
export const unsent = (box: string) => kept.get(box) ?? EMPTY
export const keep = (box: string, d: Partial<Unsent>) => void kept.set(box, { ...unsent(box), ...d })
/** A box that is open now shows what was changed from outside. */
export const onChanged = (f: () => void) => (open.add(f), () => void open.delete(f))
const change = (box: string, d: Partial<Unsent>) => { keep(box, d); open.forEach((f) => f()) }

/** It could not be sent: it goes back in front of what was written since. */
export function giveBack(box: string, { text = "", pictures = [], files = [], music }: Partial<Unsent>) {
  const now = unsent(box)
  change(box, { text: [text, now.text].filter((x) => x.trim()).join("\n"), pictures: [...pictures.map((x) => ({ ...x, url: URL.createObjectURL(x.file) })), ...now.pictures], files: [...files, ...now.files.filter((x) => !files.some((y) => y.name === x.name))], music: music ?? now.music })
}
/** Puts words after what is there. */
export const append = (box: string, words: string) => { const { text } = unsent(box); change(box, { text: text + (text && !/\s$/.test(text) ? " " : "") + words }) }

/** Remove only the attachments handed to a combined request, keeping later edits. */
export function takeAttachments(box: string, sent: Unsent) {
  const now = unsent(box)
  change(box, {
    pictures: now.pictures.filter(p => !sent.pictures.includes(p)),
    files: now.files.filter(f => !sent.files.includes(f)),
    music: now.music === sent.music ? null : now.music,
    clips: now.clips?.filter(f => !sent.clips?.includes(f)),
  })
  for (const p of sent.pictures) URL.revokeObjectURL(p.url)
}

export function takeReference(box: string, file: File) {
  change(box, { clips: unsent(box).clips?.filter(f => f !== file) })
}
