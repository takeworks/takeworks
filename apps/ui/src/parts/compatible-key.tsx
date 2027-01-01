import { useEffect, useState, type FormEvent } from "react"
import { $t } from "@/lib/i18n"
import { send, loadSettings, patch, notify } from "@/lib/store"
import type { Settings } from "@/lib/types"

interface Profile { installed: boolean; base_url?: string; model?: string; last4?: string }

export function CompatibleKey() {
  const [saved, setSaved] = useState<Profile>(), [edit, setEdit] = useState(false)
  const [url, setUrl] = useState(""), [model, setModel] = useState(""), [key, setKey] = useState("")
  const [busy, setBusy] = useState(false), [error, setError] = useState("")
  const display = (profile: Profile) => {
    setSaved(profile); setUrl(profile.base_url ?? ""); setModel(profile.model ?? ""); setKey(""); setEdit(false)
  }
  useEffect(() => { void send<Profile>("byok").then(display, (e: Error) => setError(e.message)) }, [])
  const update = async (remove: boolean) => {
    if (busy) return
    setBusy(true); setError("")
    try {
      display(await send<Profile>("byok", remove ? { remove } : { base_url: url.trim(), model: model.trim(), key: key.trim() }))
      if (remove) await loadSettings()
      else patch({ settings: await send<Settings>("settings", { agent: "byok" }) })
      notify(remove ? $t`Key removed from this computer` : $t`BYOK saved and selected`)
    } catch (e) { setError((e as Error).message) } finally { setBusy(false) }
  }
  const save = (event: FormEvent) => { event.preventDefault(); void update(false) }
  return <div className="keyRow_">
    {saved?.installed && !edit ? <div className="kd_">
      <span>{saved.model} · {saved.base_url} · ••••{saved.last4}</span>
      <button type="button" className="gh sm" disabled={busy} onClick={() => setEdit(true)}>{$t`Edit`}</button>
      <button type="button" className="gh sm" disabled={busy} onClick={() => void update(true)}>{$t`Remove key`}</button>
    </div> : saved && <form className="byokForm" onSubmit={save}>
      <label>Base URL<input required type="url" value={url} onChange={(e) => setUrl(e.target.value)} placeholder="https://api.example.com/v1" spellCheck={false} /></label>
      <label>Model ID<input required value={model} onChange={(e) => setModel(e.target.value)} placeholder="model-id" spellCheck={false} /></label>
      <label>API key<input required type="password" autoComplete="off" value={key} onChange={(e) => setKey(e.target.value)} placeholder={$t`Paste your key`} /></label>
      <small id="byokHelp">{$t`Use a trusted Chat Completions endpoint with streaming and tools. Requests and your key go to this URL. Set spending limits with your provider.`}</small>
      <div>{edit && <button type="button" className="gh sm" disabled={busy} onClick={() => display(saved)}>{$t`Cancel`}</button>}
        <button type="submit" className="primary sm" aria-describedby="byokHelp" disabled={busy || !url.trim() || !key.trim() || !model.trim()}>{busy ? $t`Saving` : $t`Save and use`}</button></div>
    </form>}
    {saved?.installed && !edit && <small className="dim">{$t`The provider checks your key on the first request. Manage spending limits there.`}</small>}
    {error && <small role="alert" className="errorText_">{error}</small>}
  </div>
}
