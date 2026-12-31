// Files from outside the window
import { useEffect, useRef, useState } from "react"
import { addClips, linkFolders, type Clip } from "@/lib/footage"
import { notify } from "@/lib/store"
import { $t } from "@/lib/i18n"

/** Files let go anywhere on the page. On the timeline they are also put there. */
export function useOutside(scope: string, isOn: boolean, put: (L: Clip[], x: number, y: number) => void) {
  const [over, setOver] = useState(false), last = useRef(put); last.current = put
  useEffect(() => {
    if (!isOn) return
    let n = 0
    const a = new AbortController(), o = { signal: a.signal }, has = (e: DragEvent) => !!e.dataTransfer?.types.includes("Files")
    addEventListener("dragenter", (e) => { if (has(e) && ++n) setOver(true) }, o)
    addEventListener("dragleave", (e) => { if (has(e) && --n <= 0) { n = 0; setOver(false) } }, o)
    addEventListener("drop", (e) => {
      if (!has(e)) return
      e.preventDefault(); n = 0; setOver(false)
      const D = [...e.dataTransfer!.items].map((x) => x.webkitGetAsEntry?.()).filter((x) => x?.isDirectory).map((x) => x!.name), F = [...e.dataTransfer!.files].filter((f) => !D.includes(f.name)), { clientX: x, clientY: y } = e
      if (F.length) void addClips(F, scope).then((L) => last.current(L, x, y))
      if (D.length) { notify($t`Choose “${D[0]!}” in the next window to link it`); void linkFolders(scope) }
    }, o)
    return () => a.abort()
  }, [scope, isOn])
  return over
}
