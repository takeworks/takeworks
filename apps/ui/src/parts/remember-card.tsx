// Shown under a message that revealed a lasting preference: keep it for this channel, for every video, or let it go.
import { patch, go, work, useStore } from "@/lib/store"
import type { Message, Video } from "@/lib/types"
import { SHARED } from "@/lib/style"
import { $t } from "@/lib/i18n"

export function RememberCard({ m, p }: { m: Message; p: Video }) {
  const x = m.remember, d = useStore((s) => s.projectList.find((y) => y.id === p.project)), kept = useStore((s) => (x?.waiting === SHARED ? $t`all videos` : s.projectList.find((y) => y.id === x?.waiting)?.name))
  if (!x || (x.st === "done" && !x.waiting)) return null
  const answer = (waiting: string, again?: boolean) => void work("remember", { t: m.t, waiting: waiting, again })
  if (x.st === "done") return <div className="learnCard_" data-done="" role="status"><span>{$t`Remembered for ${kept ?? $t`a deleted project`}`}</span>{kept && <button className="gh sm" onClick={() => { patch({ libraryTab: "style" }); go(x.waiting === SHARED ? "video" : "project/" + x.waiting) }}>{$t`View`}</button>}<button className="gh sm" onClick={() => answer("", true)}>{$t`Undo`}</button></div>
  return <div className="learnCard_" role="group" aria-label={$t`Remember this for next time?`}><small>{$t`Remember this for next time?`}</small><p>{x.t}</p><div>{d && <button className="primary sm" onClick={() => answer(d.id)}>{$t`For ${d.name}`}</button>}<button className={d ? "sub sm" : "primary sm"} onClick={() => answer(SHARED)}>{$t`For all videos`}</button><button className="gh sm" onClick={() => answer("")}>{$t`Only this once`}</button></div></div>
}
