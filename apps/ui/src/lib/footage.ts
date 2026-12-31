// The user's own clips, pictures and music. Every file sits at one level: all projects, one project, or one video
import { serverText } from "./format"
import { notify, patch, read, call } from "./store"
import { $t } from "./i18n"

export interface Clip { id: string; name: string; kind: "video" | "image" | "audio"; scope: string; size: number; added: number; credit: string; source?: string; /** the linked folder it is in */ folder?: string; seconds?: number; w?: number; h?: number; sound?: boolean }

/** A folder on this computer whose files can be used without copying them in */
export interface LinkedFolder { id: string; name: string; path: string; scope: string; added: number; state: "ready" | "missing" | "denied"; files: number; is_cut_off: boolean }

export const ACCEPT = "video/*,audio/*,image/*,.mkv,.webm,.heic,.flac"
export const stem = (n: string) => n.replace(/\.[^.]+$/, "")
const get = <T,>(path: string) => fetch(path).then((r) => (r.ok ? (r.json() as Promise<T>) : Promise.reject(Error(path))))
const loadFiles = () => get<Clip[]>("/api/footage").then((clips) => patch({ clips }), () => {})
/** What is known at once, then again after the app looked for new files in linked folders. */
export async function loadClips() {
  await loadFiles()
  try { const folders = await get<LinkedFolder[]>("/api/footage-folders"); patch({ folders }); if (folders.length) await loadFiles() } catch { /* the next look tries again */ }
}
const setFolders = async (d: object) => { try { patch({ folders: await call<LinkedFolder[]>("footage-folders", d) }); await loadFiles(); return true } catch { return false } }
/** The system asks which folders. Closing its window changes nothing. */
export async function linkFolders(scope: string) {
  if (read().linking) return
  const before = new Set(read().folders.map((f) => f.id))
  patch({ linking: true })
  if (await setFolders({ choose: true, scope })) {
    const added = read().folders.filter((f) => !before.has(f.id))
    if (added.length) notify(added.length === 1 ? $t`Linked “${added[0]!.name}”. Type @ to use it` : $t`Linked ${added.length} folders. Type @ to use them`)
  }
  patch({ linking: false })
}
export const chooseFolderAgain = (id: string) => setFolders({ choose: true, id })
export const moveFolder = (id: string, scope: string) => setFolders({ id, scope })
export const unlinkFolder = (id: string) => setFolders({ id, remove: true })
/** Folders a video or project sees. */
export const visibleFolders = (S: string[]) => read().folders.filter((f) => S.includes(f.scope))
export const editClip = (id: string, d: { name?: string; scope?: string; credit?: string; remove?: true }) => call<Clip[]>("footage-edit", { id, ...d }).then((clips) => (patch({ clips }), true), () => false)

/** Every name that can follow an @, with and without the extension. */
export const clipNames = () => [...read().folders.map((f) => f.name), ...read().clips.flatMap((c) => [c.name, stem(c.name)])]

/** What a video or project sees, nearest level first. A nearer file hides a farther one with the same name. */
export function levels(video?: string | null, project?: string | null) { return [...(video ? [`video:${video}`] : []), ...(project ? [`project:${project}`] : []), "all"] }
export function visible(L: Clip[], S: string[]) {
  const seen = new Set<string>()
  return S.flatMap((s) => L.filter((c) => c.scope === s).sort((a, b) => Number(!!a.folder) - Number(!!b.folder) || b.added - a.added)).filter((c) => { const k = c.name.toLowerCase(); return !seen.has(k) && seen.add(k) })
}
export function scopeName(s: string) {
  const [k, i] = s.split(":")
  return k === "project" ? (read().projectList.find((d) => d.id === i)?.name ?? "Project") : k === "video" ? (read().ds.find((p) => p.id === i)?.name ?? "Video") : $t`All projects`
}

/** Upload one after another, so a few large clips do not fight for the disk. Progress goes to the store. */
let line: Promise<unknown> = Promise.resolve()
export function addClips(files: File[], scope: string): Promise<Clip[]> {
  const run = async () => {
    const out: Clip[] = []
    for (const [i, f] of files.entries()) {
      try {
        out.push(await new Promise<Clip>((ok, no) => {
          const x = new XMLHttpRequest()
          x.open("POST", `/api/footage?name=${encodeURIComponent(f.name)}&scope=${encodeURIComponent(scope)}`)
          x.setRequestHeader("X-SK", "1")
          const show = (n: number) => patch({ adding: { name: f.name, part: (i + n) / files.length } })
          show(0)
          x.upload.onprogress = (e) => { if (e.lengthComputable) show(e.loaded / e.total) }
          x.onerror = () => no(Error($t`Could not send the file`))
          x.onload = () => { let j: Clip & { error?: string }; try { j = JSON.parse(x.responseText) } catch { return no(Error($t`Could not send the file`)) } if (x.status === 200) ok(j); else no(Error(serverText(j.error ?? "") || $t`Could not send the file`)) }
          x.send(f)
        }))
      } catch (e) { notify(`${f.name}: ${(e as Error).message}`) }
    }
    patch({ adding: null })
    await loadClips()
    return out
  }
  const r = line.then(run, run)
  line = r
  return r
}
