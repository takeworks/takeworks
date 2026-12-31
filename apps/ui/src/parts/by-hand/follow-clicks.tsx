// A screen recording comes closer where somebody clicked. It makes ordinary points, so a hand can change them afterwards
import { useState } from "react"
import { SegmentedControl } from "@/components/ui/knowns/segmented-control"
import { edit } from "@/lib/editor"
import { $t } from "@/lib/i18n"
import { isMoving, isStill, poseAt } from "@/lib/moves"
import type { FollowStrength, Placed } from "@/lib/timeline"

const STRENGTHS: [FollowStrength, string][] = [["weak", $t`Weak|zoom`], ["medium", $t`Medium|zoom`], ["strong", $t`Strong|zoom`]]

/** Only a recording that was made with its clicks can follow them. */
export const canFollow = (x: Placed) => x.track === "main" && !!x.file.clicks?.length
/** Whether a hand gave it a place, a size or points for them. The server refuses to replace that unasked. */
const isByHand = (x: Placed) => (x.follows ? !!x.follows.by_hand : (isMoving(x) && !!(x.keys!.x || x.keys!.y || x.keys!.scale)) || !isStill({ ...poseAt(x, 0), rotation: 0, opacity: 1 }))

export function FollowClicks({ L }: { L: Placed[] }) {
  // what waits for an answer, because it would replace something made by hand. `null`: not following any more
  const [wish, setWish] = useState<FollowStrength | null | undefined>(undefined)
  const on = L.some((x) => x.follows), all = new Set(L.map((x) => x.follows?.strength)), one = all.size === 1 ? [...all][0] : undefined, byHand = L.some(isByHand)
  const follow = (strength: FollowStrength | null, replace = false) => {
    if (byHand && !replace) return setWish(strength)
    setWish(undefined)
    void edit({ do: "follow_clicks", ids: L.map((x) => x.id), ...(strength && { strength }), ...(replace && { replace }) })
  }
  const asks = wish !== undefined && byHand
  return <>
    <label className="heMute"><input type="checkbox" checked={asks ? wish !== null : on} onChange={(e) => follow(e.target.checked ? "medium" : null)} />{$t`Follow the clicks`}</label>
    {(asks ? wish !== null : on) && <SegmentedControl size="sm" className="heSpeeds" aria-label={$t`How close it comes`} value={(asks ? wish : one) ?? ""} onValueChange={(v) => follow(v as FollowStrength)} options={STRENGTHS.map(([value, label]) => ({ value, label }))} />}
    {asks && <div className="heFail" role="alert"><p>{wish ? $t`You set the place, zoom or points of this part by hand. Following the clicks replaces them.` : $t`You changed the points by hand. They go away when it no longer follows the clicks.`}</p>
      <div className="heAnswer"><button type="button" className="sub sm" onClick={() => follow(wish, true)}>{wish ? $t`Replace them` : $t`Take them away`}</button><button type="button" className="gh sm" onClick={() => setWish(undefined)}>{$t`Keep mine`}</button></div></div>}
  </>
}
