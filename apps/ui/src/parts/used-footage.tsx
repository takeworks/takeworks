// One small line under the result: which of the user's own files are in the video, at which second, and which are not
import { mmss } from "@/lib/format"
import { stem } from "@/lib/footage"
import type { Video } from "@/lib/types"
import { $t, translate } from "@/lib/i18n"
import { Icon } from "./icon"

const seek = (t: number) => dispatchEvent(new CustomEvent("seek-to", { detail: t }))

export function UsedFootage({ p }: { p: Video }) {
  const r = p.footage_report, used = r?.used ?? [], unused = r?.unused ?? [], folders = r?.folders ?? []
  if (!r || p.running || (!used.length && !unused.length && !folders.length)) return null
  const own = used.filter((f) => !f.folder).length
  const said = [...folders.map((f) => $t`Used ${f.used} of ${f.files} files from “${f.name}”`), own > 0 && (own === 1 ? $t`Used 1 file from Footage` : $t`Used ${own} files from Footage`), unused.length > 0 && $t`${unused.length} not used`].filter(Boolean).join(" · ")
  if (!used.length && !unused.length) return <p className="uf_">{said}</p>
  return <details className="uf_">
    <summary><Icon n="shortcut" /><span>{said}</span><Icon n="chevron" /></summary>
    <ul>
      {used.map((f, i) => <li key={i}><b title={f.name}>{stem(f.name)}</b><span>{f.at?.length ? f.at.slice(0, 6).map((t) => <button type="button" key={t} aria-label={$t`Go to ${mmss(t)}`} onClick={() => seek(t)}>{mmss(t)}</button>) : <small>{$t`In the video`}</small>}</span></li>)}
      {unused.map((f, i) => <li key={"u" + i} data-off=""><b title={f.name}>{stem(f.name)}</b><small>{translate(f.reason ?? "") || $t`The agent left it out`}</small></li>)}
    </ul>
  </details>
}
