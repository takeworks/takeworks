// Exporting asks where to save first, with the macOS save panel. In a plain browser there is no panel, so the file stays in the app.
import { useEffect, useRef } from "react"
import { saveNow } from "./edits"
import { $t } from "./i18n"
import { call, notify, workOn } from "./store"
import type { Video } from "./types"

let asking = false
/** undefined: the user closed the panel. "": no panel here. */
async function askWhere(name: string): Promise<string | undefined> {
  if (asking) return undefined
  asking = true
  try {
    const r = await call<{ path?: string; cancelled?: boolean; unavailable?: boolean }>("save-dialog", { name })
    return r.cancelled ? undefined : (r.path ?? "")
  } catch { return undefined } finally { asking = false }
}
export async function exportVideo(p: Video) {
  const volume = await askWhere(p.name)
  await saveNow() // what was changed on the picture just now belongs in the file
  if (volume !== undefined) await workOn(p.id, "export", volume ? { save_to: volume } : {})
}
export async function saveCopy(p: Video) {
  const volume = await askWhere(p.name)
  if (volume) await workOn(p.id, "save_copy", { save_to: volume })
  else if (volume === "") await workOn(p.id, "reveal_video")
}
/** The folder the video was saved in, short enough to show. */
export const savedIn = (path: string) => path.replace(/^\/Users\/[^/]+/, "~").replace(/\/[^/]+$/, "") || "/"
/** The user may go on while a file is made. When it is ready and shows less than there is now, that is said. */
export function useExportNotice(p: Video) {
  const was = useRef(false), is = p.running && p.current === "export", { st } = p.steps.export
  useEffect(() => {
    if (was.current && !p.running && !p.error && !st) notify($t`The file is ready. It does not have what you changed while it was made: export again for that`)
    was.current = is
  }, [is, p.running])
}
