// Footage: every file the user brought, for all projects, one project or one video
import { FootageTab } from "@/parts/footage"
import { useStore } from "@/lib/store"
import { $t } from "@/lib/i18n"

export function FootageScreen() {
  const n = useStore((s) => s.clips.length)
  return (
    <div className="start center"><div className="tv_">
      <header><div><h1>Footage</h1><p>{n ? $t`${n} file(s). Type @ in any box to use one.` : $t`Your own clips, pictures and music, ready for the agent.`}</p></div></header>
      <FootageTab />
    </div></div>
  )
}
