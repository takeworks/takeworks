import { mmss, serverText } from "@/lib/format"
// Attach images, music, text documents or whole folders: pick, paste, or drag and drop into the window. Pending items sit as a small row above the input box.
import { useEffect, useRef, useState, type ClipboardEvent, type ReactNode } from "react"
import { appear, leave } from "@/lib/motion"
import { notify, send } from "@/lib/store"
import type { AttachedPicture, Track } from "@/lib/types"
import { keep, onChanged, unsent, type PendingMusic, type PendingPicture, type WaitingText } from "@/lib/unsent"
import { Menu, type MenuItem } from "@/components/ui/knowns/menu"
import { Icon } from "./icon"
import { List } from "./common"
import { CellButton } from "./cell-button"
import { $t } from "@/lib/i18n"

const isText = (f: File) => /\.(md|txt|csv|srt|vtt)$/i.test(f.name) && f.size < 400_000
const isFilm = (f: File) => f.type.startsWith("video/") || /\.(mp4|mov|m4v|webm|mkv)$/i.test(f.name)
export const isAudio = (f: File) => f.type.startsWith("audio/") || /\.(mp3|wav|m4a|aac|flac|ogg|aiff?)$/i.test(f.name)
type FileRow = File & { pathTo?: string }
const pathOf = (f: FileRow) => f.pathTo || f.webkitRelativePath || f.name
/** Hidden files, locks, and developer-machine folders are never taken. */
const skipped = (f: FileRow) => pathOf(f).split("/").some((x) => x.startsWith(".") || /^(node_modules|__MACOSX|venv|dist|build)$/i.test(x)) || /(secret|password|credential|\.env|\.pem$|\.key$|id_rsa)/i.test(f.name)
/** Open the dragged-in folder and take every file inside, up to 2000. */
async function openFolder(e: FileSystemEntry, O: FileRow[]): Promise<void> {
  if (O.length >= 2000 || e.name.startsWith(".")) return
  if (e.isFile) return new Promise((r) => (e as FileSystemFileEntry).file((f) => { O.push(Object.assign(f, { pathTo: e.fullPath.slice(1) })); r() }, () => r()))
  if (/^(node_modules|venv|dist|build)$/i.test(e.name)) return
  const d = (e as FileSystemDirectoryEntry).createReader()
  for (;;) { const L = await new Promise<FileSystemEntry[]>((r) => d.readEntries(r, () => r([]))); if (!L.length) return; for (const x of L) await openFolder(x, O) }
}
let number = 0
const isPicture = (f: File) => f.type.startsWith("image/") || /\.(jpe?g|png|webp|gif|heic|heif)$/i.test(f.name)

/** Upload each image to the video, in order. If one image is bad, stop and throw an error. */
export async function sendPictures(id: string, L: PendingPicture[]) {
  const O: AttachedPicture[] = []
  for (const x of L) {
    const r = await fetch(`/api/${id}/picture?name=${encodeURIComponent(x.file.name)}`, { method: "POST", headers: { "X-SK": "1" }, body: x.file }), j = await r.json()
    if (!r.ok) throw Error(serverText(j.error) || $t`Could not send the image`)
    O.push(j)
  }
  return O
}

/** Upload an audio file to the user's music library so it can be attached as the music of a video. */
export async function uploadSong(file: File): Promise<Track> {
  const r = await fetch(`/api/music?name=${encodeURIComponent(file.name)}`, { method: "POST", headers: { "X-SK": "1" }, body: file }), j = await r.json()
  if (!r.ok) throw Error(serverText(j.error) || $t`Could not add the song`)
  return j as Track
}

export interface AttachmentOptions {
  /** When an audio file is dropped and the user chooses to use it as a voice recording instead of music. */
  onVoice?: (f: File) => void
  /** True when the user already typed a prompt (so a dropped song attaches as music right away). */
  hasIdea?: () => boolean
  /** Films wait here with the rest instead of being passed on one by one. */
  keepsClips?: boolean
}

/** box: whose files they are. other: files that are not images, text or music dropped in are passed to this function. */
export function useAttachments(box: string, other?: (f: File, all: File[]) => void, footage?: () => void, options?: AttachmentOptions): { ds: PendingPicture[]; patch: (L: PendingPicture[]) => void; button: ReactNode; musicButton: ReactNode; row: ReactNode; instructions: (e: ClipboardEvent) => void; drop_at: boolean; /** text documents waiting */ files: WaitingText[]; setFiles: (L: WaitingText[]) => void; /** song attached as background music */ music: PendingMusic | null; clips: File[]; setClips: (L: File[]) => void; setMusic: (m: PendingMusic | null) => void; attachMusic: (f: File) => Promise<void>; folderPick: () => void } {
  const [ds, showList] = useState(unsent(box).pictures), [drop_at, setDropping] = useState(false), fileInput = useRef<HTMLInputElement>(null), musicInput = useRef<HTMLInputElement>(null), tm = useRef<HTMLInputElement>(null), now = useRef(ds), [files, showFiles] = useState(unsent(box).files), thisFile = useRef(files)
  const [music, showMusic] = useState<PendingMusic | null>(unsent(box).music), [uploadingMusic, setUploadingMusic] = useState(false), [tracks, setTracks] = useState<Track[]>([]), [pendingAudio, setPendingAudio] = useState<File | null>(null)
  const [clips, showClips] = useState(unsent(box).clips ?? []), setClips = (clips: File[]) => { keep(box, { clips }); showClips(clips) }, clipInput = useRef<HTMLInputElement>(null), theseClips = useRef(clips)
  now.current = ds; thisFile.current = files; theseClips.current = clips
  const setList = (pictures: PendingPicture[]) => { keep(box, { pictures }); showList(pictures) }, setFiles = (files: WaitingText[]) => { keep(box, { files }); showFiles(files) }, setMusic = (m: PendingMusic | null) => { keep(box, { music: m }); showMusic(m) }
  useEffect(() => onChanged(() => { showList(unsent(box).pictures); showFiles(unsent(box).files); showMusic(unsent(box).music); showClips(unsent(box).clips ?? []) }), [box])
  const refreshTracks = () => { void send<Track[]>("music").then(setTracks, () => {}) }
  useEffect(refreshTracks, [])
  const attachMusic = async (f: File) => {
    if (uploadingMusic) return
    setUploadingMusic(true)
    try {
      const t = await uploadSong(f)
      setMusic({ code: t.code, name: t.name, duration: t.duration, bpm: t.bpm })
      setTracks((prev) => [t, ...prev.filter((x) => x.code !== t.code)])
      notify($t`Attached music: ${t.name}`)
    } catch (e) { notify((e as Error).message || $t`Could not add the song`) } finally { setUploadingMusic(false) }
  }
  const add = (F: File[]) => {
    const A = F.filter(isPicture), leftover = 20 - now.current.length
    if (A.length > leftover) notify($t`You can attach up to 20 images at a time`)
    if (A.length) setList([...now.current, ...A.slice(0, Math.max(0, leftover)).map((file) => ({ k: ++number, file, url: URL.createObjectURL(file) }))])
    void addText(F.filter(isText))
    const audio = F.filter((f) => !isPicture(f) && !isText(f) && isAudio(f))
    if (audio.length) {
      if (options?.onVoice && !options.hasIdea?.()) setPendingAudio(audio[0])
      else void attachMusic(audio[0])
    }
    const films = options?.keepsClips ? F.filter(isFilm) : []
    if (films.length) setClips([...theseClips.current, ...films])
    const rest = F.filter((f) => !isPicture(f) && !isText(f) && !isAudio(f) && !films.includes(f))
    if (rest.length) { if (other) other(rest[0], rest); else if (!A.length && !audio.length) notify($t`Only images work here`) }
  }
  const addText = async (F: FileRow[]) => {
    const M: WaitingText[] = []
    let leftover = 180_000 - thisFile.current.reduce((n, x) => n + x.wording.length, 0)
    for (const f of F.slice(0, 20)) { const wording = (await f.text()).slice(0, 60_000); if (wording.trim() && wording.length <= leftover) { leftover -= wording.length; M.push({ k: ++number, name: pathOf(f), wording }) } }
    if (M.length) setFiles([...thisFile.current.filter((x) => !M.some((y) => y.name === x.name)), ...M].slice(-20))
    return M.length
  }
  /** A whole folder: take the images and text documents, and say clearly what was not taken. */
  const addFolder = async (F: FileRow[]) => {
    const L = F.filter((f) => !skipped(f)).sort((a, b) => pathOf(a).localeCompare(pathOf(b), undefined, { numeric: true })), A = L.filter(isPicture), leftover = 20 - now.current.length, take = A.slice(0, Math.max(0, leftover))
    if (take.length) add(take)
    const n = await addText(L.filter(isText)), shortcut = L.filter((f) => /^(video|audio)\//.test(f.type)).length
    if (!take.length && !n) return notify(shortcut ? $t`This folder only has video or audio. Add those through Footage` : $t`No photos or text files in that folder`)
    if (A.length > take.length) notify($t`Added ${take.length} of ${A.length} photos. A video takes up to 20`)
    else if (shortcut) notify($t`Took the images and documents. Add the ${shortcut} video or audio files through Footage`)
  }
  const patch = (L: PendingPicture[]) => { for (const x of now.current) if (!L.includes(x)) setTimeout(() => URL.revokeObjectURL(x.url), 1500); setList(L) }
  const addNew = useRef({ add, addFolder })
  addNew.current = { add, addFolder }
  useEffect(() => {
    let n = 0
    const transcribe = new AbortController(), o = { signal: transcribe.signal }, installed = (e: DragEvent) => !!e.dataTransfer?.types.includes("Files")
    addEventListener("dragenter", (e) => { if (installed(e) && ++n) setDropping(true) }, o)
    addEventListener("dragover", (e) => { if (installed(e)) e.preventDefault() }, o)
    addEventListener("dragleave", (e) => { if (installed(e) && --n <= 0) { n = 0; setDropping(false) } }, o)
    addEventListener("drop", (e) => { if (installed(e)) { e.preventDefault(); n = 0; setDropping(false)
      const V = [...e.dataTransfer!.items].map((x) => x.webkitGetAsEntry?.()).filter((x): x is FileSystemEntry => !!x), D = V.filter((x) => x.isDirectory), F = [...e.dataTransfer!.files]
      if (!D.length) return addNew.current.add(F)
      const margin = F.filter((f) => !D.some((d) => d.name === f.name)), O: FileRow[] = []
      if (margin.length) addNew.current.add(margin)
      void (async () => { for (const x of D) await openFolder(x, O); await addNew.current.addFolder(O) })() } }, o)
    return () => transcribe.abort()
  }, [])
  const musicItems: MenuItem[] = [
    { id: "upload", label: $t`Choose song file`, icon: <Icon n="music" />, description: ".mp3, .wav, .m4a, .aac, .flac" },
    ...tracks.map((t): MenuItem => ({ id: `track:${t.code}`, label: t.name, icon: <Icon n="music" />, description: `${Math.round(t.bpm)} BPM · ${mmss(t.duration)}`, kind: "radio", checked: music?.code === t.code })),
    ...(music ? [{ id: "clear", label: $t`Remove music`, icon: <Icon n="x" /> }] : []),
  ]
  const onMusicSelect = (i: { id: string }) => {
    if (i.id === "upload") return musicInput.current!.click()
    if (i.id === "clear") return setMusic(null)
    if (i.id.startsWith("track:")) {
      const code = i.id.slice(6), t = tracks.find((x) => x.code === code)
      if (t) setMusic({ code: t.code, name: t.name, duration: t.duration, bpm: t.bpm })
    }
  }
  return {
    ds, patch, drop_at, files, setFiles, clips, setClips, music, setMusic, attachMusic, folderPick: () => tm.current!.click(),
    instructions: (e) => { const F = [...e.clipboardData.files].filter(isPicture); if (F.length) { e.preventDefault(); add(F) } },
    button: <>
      <Menu aria-label={$t`Attach`} align="start" items={[...(options?.keepsClips ? [{ id: "clips", label: $t`Clips`, icon: <Icon n="display" />, description: $t`Your own footage, picture and sound` }] : []), { id: "music", label: $t`Music`, icon: <Icon n="music" />, description: $t`Attach a song as the music` }, { id: "picture", label: $t`Photo`, icon: <Icon n="picture" /> }, { id: "text", label: $t`Text files`, icon: <Icon n="file" />, description: ".md, .txt, .csv, .srt" }, { id: "effort", label: $t`Folder`, icon: <Icon n="open" />, description: $t`Photos and text files inside` }, ...(footage ? [{ id: "footage", label: "Footage", icon: <Icon n="shortcut" />, description: $t`Your clips, pictures and music` }] : [])]}
        onSelect={(i) => (i.id === "clips" ? clipInput.current!.click() : i.id === "music" ? musicInput.current!.click() : i.id === "footage" ? footage!() : (i.id === "effort" ? tm : fileInput).current!.click())} trigger={<CellButton music={$t`Attach, or paste and drop`} aria-label={$t`Attach`} icon={<Icon n="plus" />} />} />
      <input type="file" ref={(e) => { tm.current = e; if (e) e.webkitdirectory = true }} multiple hidden onChange={(e) => { const F = [...(e.target.files ?? [])]; e.target.value = ""; void addFolder(F) }} />
      <input type="file" ref={fileInput} accept="image/*,.heic,.heif,.md,.txt,.csv,.srt,.vtt" multiple hidden onChange={(e) => { add([...(e.target.files ?? [])]); e.target.value = "" }} />
      {options?.keepsClips && <input type="file" ref={clipInput} accept="video/*,.mkv" multiple hidden onChange={(e) => { add([...(e.target.files ?? [])]); e.target.value = "" }} />}
      <input type="file" ref={musicInput} accept="audio/*,.mp3,.wav,.m4a,.aac,.flac,.ogg" hidden onChange={(e) => { const f = e.target.files?.[0]; e.target.value = ""; if (f) void attachMusic(f) }} />
    </>,
    musicButton: <Menu aria-label={$t`Music`} align="start" items={musicItems} onSelect={onMusicSelect} trigger={<CellButton music={uploadingMusic ? $t`Adding song` : music ? $t`Music: ${music.name}` : $t`Attach music`} aria-label={music ? $t`Music: ${music.name}` : $t`Attach music`} loading={uploadingMusic} onClick={refreshTracks}><span className="ck_"><Icon n="music" /></span></CellButton>} />,
    row: <>{(files.length > 0 || clips.length > 0 || !!music || !!pendingAudio) && <div className="tkc_">
      {clips.map((x, i) => <span key={`${i} ${x.name}`} data-tip={x.name}><Icon n="display" /><b>{x.name}</b><button type="button" aria-label={$t`Remove ${x.name}`} onClick={() => setClips(clips.filter((y) => y !== x))}><Icon n="x" /></button></span>)}
      {music && <span className="tkc_music" data-tip={music.name}><Icon n="music" /><b>{$t`Music`}: {music.name}</b><button type="button" aria-label={$t`Remove music ${music.name}`} onClick={() => setMusic(null)}><Icon n="x" /></button></span>}
      {pendingAudio && <span className="tkc_ask"><Icon n="music" /><b>{pendingAudio.name}</b><button type="button" className="tkc_act primary" onClick={() => { const f = pendingAudio; setPendingAudio(null); void attachMusic(f) }}>{$t`Use as music`}</button>{options?.onVoice && <button type="button" className="tkc_act" onClick={() => { const f = pendingAudio; setPendingAudio(null); options.onVoice!(f) }}>{$t`Use as voice`}</button>}<button type="button" aria-label={$t`Cancel`} onClick={() => setPendingAudio(null)}><Icon n="x" /></button></span>}
      {files.map((x) => <span key={x.k} data-tip={x.name}><Icon n="file" /><b>{x.name.split("/").pop()}</b><button type="button" aria-label={$t`Remove ${x.name}`} onClick={() => setFiles(files.filter((y) => y.k !== x.k))}><Icon n="x" /></button></span>)}
    </div>}<div className="anhc"><List ds={ds} lock={(x) => x.k} mentions={appear} go={leave}>
      {(x) => <div className="picture1"><img src={x.url} alt={x.file.name} /><button type="button" aria-label={$t`Remove image ${x.file.name}`} onClick={() => patch(now.current.filter((y) => y.k !== x.k))}><Icon n="x" /></button></div>}
    </List></div></>,
  }
}
