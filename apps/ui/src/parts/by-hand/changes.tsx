// What a change that waits for a yes did to the timeline
import type { Change, ChangeKind } from "@/lib/review"
import { $t } from "@/lib/i18n"

const VERBS: Record<ChangeKind, string> = { added: $t`Added `, removed: $t`Removed `, moved: $t`Moved `, trimmed: $t`Trimmed `, changed: $t`Changed the look or sound of ` }
/** What happened on the timeline, in words. A click goes there, also to what is gone. */
export function Changes({ L, to }: { L: Change[]; to: (id: string, old: boolean) => void }) {
  const kinds = (Object.keys(VERBS) as ChangeKind[]).map((k) => ({ k, own: L.filter((x) => x.kind === k) })).filter((x) => x.own.length)
  return <>{kinds.map(({ k, own }) => <small className="heDid" key={k}>{VERBS[k]}{own.length > 3 ? $t`${own.length} items` : own.map((x, i) => <span key={x.id}>{i ? (i === own.length - 1 ? $t` and ` : ", ") : ""}<button type="button" className="sceneLink" onClick={() => to(x.id, k === "removed")}>{x.name}</button></span>)}</small>)}</>
}
