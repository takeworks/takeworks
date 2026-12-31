// The small window of its own that says a new version is ready. The desktop side opens and closes it.
import { useEffect, useState } from "react"
import { Button } from "@/components/ui/knowns/button"
import { send } from "@/lib/store"
import type { VideoBrief } from "@/lib/types"
import { $t } from "@/lib/i18n"
import { installUpdate, postponeUpdate, useUpdate } from "@/lib/updates"
import { Notice } from "@/parts/common"
import { BrandMark } from "@/parts/logo"

/** Whether a video is being made. A restart would stop it. */
function useWorking() {
  const [working, set] = useState(false)
  useEffect(() => {
    const look = () => void send<VideoBrief[]>("videos").then((all) => set(all.some((v) => v.running)), () => {})
    look()
    const timer = setInterval(look, 3000)
    return () => clearInterval(timer)
  }, [])
  return working
}

export function UpdateWindow() {
  const u = useUpdate(), working = useWorking(), restarting = u?.stage === "installing"
  useEffect(() => {
    const close = (e: KeyboardEvent) => { if (e.key === "Escape") postponeUpdate() }
    addEventListener("keydown", close)
    return () => removeEventListener("keydown", close)
  }, [])
  if (!u?.version) return null
  return (
    <main className="update-window" data-tauri-drag-region>
      <BrandMark />
      <h1 data-tauri-drag-region>{$t`TakeWorks ${u.version} is ready`}</h1>
      <p role="status">{working && !restarting ? $t`A video is still being made. Update when it is done` : $t`You have ${u.current}. Your videos, projects and settings stay as they are`}</p>
      {!!u.notes && <section aria-label={$t`What’s new`} tabIndex={0}><h2>{$t`What’s new`}</h2><p>{u.notes}</p></section>}
      <footer>
        <Button variant="secondary" disabled={restarting} onClick={postponeUpdate}>{$t`Later`}</Button>
        <Button autoFocus loading={restarting} disabled={working} onClick={installUpdate}>{restarting ? $t`Updating` : $t`Restart to update`}</Button>
      </footer>
      <Notice />
    </main>
  )
}
