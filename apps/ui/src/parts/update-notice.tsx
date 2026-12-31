// The new version waiting at the bottom of the sidebar, and its rows in Settings
import type { Settings } from "@/lib/types"
import { call } from "@/lib/store"
import { serverText } from "@/lib/format"
import { $t } from "@/lib/i18n"
import { checkForUpdate, installUpdate, useUpdate } from "@/lib/updates"
import { Icon } from "@/parts/icon"
import { Toggle } from "@/parts/toggle"
import { SettingRow } from "@/parts/setup"

export function UpdateNotice() {
  const u = useUpdate()
  if (u?.stage !== "ready" && u?.stage !== "installing") return null
  const restarting = u.stage === "installing"
  return (
    <button type="button" className="update-notice" disabled={restarting} data-tip={$t`Restart to use version ${u.version ?? ""}`} data-is_cut="" onClick={installUpdate}>
      <Icon n="renew" /><span><b>{restarting ? $t`Updating` : $t`Restart to update`}</b><small>TakeWorks {u.version}</small></span>
    </button>
  )
}

export function UpdateRows({ c }: { c: Settings | null }) {
  const u = useUpdate()
  if (!u?.available) return null
  const says = { idle: "", checking: $t`Looking for updates`, up_to_date: $t`You have the latest version`, downloading: $t`Downloading ${u.version ?? ""}, ${u.percent ?? 0}%`, ready: $t`Version ${u.version ?? ""} is ready`, installing: $t`Updating`, failed: serverText(u.error) }[u.stage]
  const moving = u.stage === "checking" || u.stage === "downloading" || u.stage === "installing", auto = c?.auto_update !== false
  return <>
    <SettingRow name={`TakeWorks ${u.current}`} captions={<span role="status">{says || $t`Your videos, projects and settings stay as they are`}</span>}
      hand={u.stage === "ready" ? <button type="button" className="primary sm" onClick={installUpdate}>{$t`Restart`}</button> : <button type="button" className="sub sm" disabled={moving} onClick={checkForUpdate}>{$t`Check for updates`}</button>}>
      {u.stage === "ready" && !!u.notes && <p className="update-notes">{u.notes}</p>}
    </SettingRow>
    <SettingRow name={$t`Download updates automatically`} captions={$t`Downloads quietly, then waits for you to restart`} hand={<Toggle enabled={auto} name={$t`Download updates automatically`} change={(auto_update) => void call("settings", { auto_update }).catch(() => {})} />} />
  </>
}
