import { serverText } from "@/lib/format"
// Replace the machine voice with the user's own voice: show the script to read along, accept a recorded file, or go back to the previous voice.
import { useRef, useState } from "react"
import { createPortal } from "react-dom"
import { notify, read, work, receiveVideo } from "@/lib/store"
import type { Video } from "@/lib/types"
import { Icon } from "./icon"
import { useBox } from "./use-box"
import { CellButton } from "./cell-button"
import { $t } from "@/lib/i18n"

/** Mic button in the message box. Only appears when the Vietnamese video is finished building. */
export function VoiceButton({ p }: { p: Video }) {
  const [open, setOpen] = useState(false)
  if (p.language === "en" || p.steps.check?.st !== "done") return null
  return <>
    <CellButton music={p.running ? $t`Wait for the agent to finish` : $t`Replace with your voice`} aria-label={$t`Replace with your voice`} icon={<Icon n="mic" />} disabled={p.running} onClick={() => setOpen(true)} />
    {open && <VoiceBox p={p} done={() => setOpen(false)} />}
  </>
}

function VoiceBox({ p, done }: { p: Video; done: () => void }) {
  const { d, exit, ruler } = useBox(done), fileInput = useRef<HTMLInputElement>(null), [busy, setBusy] = useState(false), [script, setError] = useState("")
  const send = async (f?: File) => {
    if (!f || busy) return
    setBusy(true); setError("")
    try {
      const r = await fetch(`/api/${p.id}/swap-voice?name=${encodeURIComponent(f.name)}`, { method: "POST", headers: { "X-SK": "1" }, body: f }), j = await r.json()
      if (!r.ok) throw Error(serverText(j.error) || $t`Could not send the file`)
      if (read().id === p.id) receiveVideo(j)
      exit()
    } catch (e) { const why = (e as Error).message || $t`Could not send the file`; if (!d.current?.open) notify(why); setError(why); setBusy(false) } // it goes on after the box is closed
  }
  const oldDraw = async () => { setBusy(true); if (await work("restore_voice")) exit(); else setBusy(false) }
  return createPortal(
    <dialog className="sm_ dg_" {...ruler} ref={d} aria-label={$t`Replace with your voice`}>
      <form onSubmit={(e) => e.preventDefault()}>
        <h2>{$t`Replace with your voice`}</h2>
        <p>{$t`Read the script below, then add your file. The visuals stay the same and the agent retimes the scenes to your pace.`}</p>
        <div className="readBox_" tabIndex={0} aria-label={$t`Script to read`}>{p.script.map((s, i) => <p key={i}>{s}</p>)}</div>
        <small>{$t`Slipped up? Pause, then read the whole line again. The app cuts the bad take. Small wording changes are fine.`}</small>
        <div className="err" role="alert" hidden={!script}>{script}</div>
        <input type="file" ref={fileInput} accept="audio/*,video/*" hidden onChange={(e) => { void send(e.target.files?.[0]); e.target.value = "" }} />
        <footer>{!!p.previous_voice && <button type="button" className="gh oldBtn_" disabled={busy} onClick={oldDraw}>{$t`Back to previous voice`}</button>}<button type="button" className="gh cancelled" onClick={() => exit()}>{$t`Cancel`}</button><button type="button" className="primary" disabled={busy} onClick={() => fileInput.current!.click()}>{busy ? $t`Uploading` : $t`Choose recording`}</button></footer>
      </form>
    </dialog>, document.body)
}
