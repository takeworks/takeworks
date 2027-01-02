// Permission card in the chat panel: costs credits, or calls a tool that may change data
import { useState } from "react"
import { work } from "@/lib/store"
import type { Video } from "@/lib/types"
import { $t } from "@/lib/i18n"

export function Permission({ p }: { p: Video }) {
  const x = p.request, [busy, setBusy] = useState("")
  if (!x || x.answered !== undefined) return null
  const answered = async (approved: boolean) => { setBusy(x.code); await work("request", { code: x.code, approved }); setBusy("") }
  const tool = x.type === "tools", folder = x.type === "folder", lock = busy === x.code
  return (
    <div className="permission_" role="group" aria-label={$t`Agent asks for permission`}>
      <b>{tool ? $t`Let the agent call ${x.name} from ${x.server_name}?` : folder ? $t`Let TakeWorks read files from this folder?` : x.type === "voice" ? $t`Record again with ${x.name}?` : $t`Record the narration with ElevenLabs?`}</b>
      <p>{tool ? $t`This tool can change data. The agent wants to send:` : folder ? <code>{x.name}</code> : $t`Uses about ${x.credit} of your ElevenLabs credits.`}{x.type === "first_voice" && <> {$t`Another app asked for this video.`}</>}</p>
      {tool && x.input && <pre>{x.input}</pre>}
      <div><button type="button" className="primary sm" disabled={lock} onClick={() => void answered(true)}>{tool || folder ? $t`Allow|tool` : $t`Allow`}</button>
        <button type="button" className="sub sm" disabled={lock} onClick={() => void answered(false)}>{tool || folder ? $t`Don’t allow` : x.type === "voice" ? $t`Keep current voice` : $t`Make it without a voice`}</button></div>
    </div>
  )
}
