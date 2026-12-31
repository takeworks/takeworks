// What a right click offers, on the timeline and on the picture. It acts on what lies under the pointer
import { cloneElement, useState, type MouseEvent, type ReactElement } from "react"
import { Menu, type MenuItem, type MenuSection } from "@/components/ui/knowns/menu"
import { duplicate, edit, editor, order, pick, remove, set, trimTo, useEditor } from "@/lib/editor"
import { useStore } from "@/lib/store"
import { WINDOWS } from "@/lib/platform"
import type { Motion } from "@/lib/moves"
import { hasSpeed, speedName, type Placed, type Way } from "@/lib/timeline"
import { $t } from "@/lib/i18n"
import { Icon, type IconName } from "../icon"
import { MOTIONS } from "./movement"
import { fillAgain } from "./on-picture"
import { playAt, SPEEDS } from "./speed"
import { canCross, crossTo, WAYS } from "./transition"

const CMD = WINDOWS ? "Ctrl " : "⌘", MORE = WINDOWS ? "Ctrl Shift " : "⇧⌘", DELETE = WINDOWS ? "Del" : "⌫"

export interface TimelineActions {
  /** the picture of the video under the playhead */ at: () => number
  split: () => unknown; canSplit: boolean
  write: () => unknown; caption?: () => unknown
  undo?: () => unknown; redo?: () => unknown
  fit: () => unknown; selectAll: () => unknown
  /** keeps the agent away from the scene that is selected */ lock?: { on: boolean; change: () => unknown }
}

/** `under`: what was clicked on; null for the empty timeline; undefined where the menu has no business. */
export function ItemMenu({ L, act, under, children }: { L: Placed[]; act: TimelineActions; under?: (e: Element) => string | null | undefined; children: ReactElement<{ onContextMenu?: (e: MouseEvent) => void }> }) {
  const picked = useEditor((s) => s.picked), files = useStore((s) => !!s.p?.timeline?.items.length)
  const chosen = L.filter((x) => picked.includes(x.id)), one = chosen.length === 1 ? chosen[0] : undefined, x = chosen[0]
  const [, again] = useState(0) // the playhead may have moved since
  const open = (e: MouseEvent) => {
    const id = under?.(e.target as Element)
    if (id === undefined || editor().typing) return e.preventDefault()
    if (id === null) pick([]); else if (!editor().picked.includes(id)) pick([id])
    again((n) => n + 1)
  }
  const row = (id: string, icon: IconName, label: string, shortcut?: string, more: Partial<MenuItem> = {}): MenuItem => ({ id, label, shortcut, icon: <Icon n={icon} />, ...more })
  const sounds = chosen.filter((y) => y.file.sound), pictures = chosen.length > 0 && chosen.every((y) => y.track === "main"), over = chosen.length > 0 && chosen.every((y) => y.track === "layer"), moves = pictures || over
  const n = act.at(), inside = !!one && n > one.start && n < one.end
  const items: MenuSection[] = x ? [
    { id: "cut", items: [
      row("split", "cut", $t`Split at the playhead`, "S", { disabled: !act.canSplit }),
      row("from", "trimStart", $t`Start at the playhead`, "[", { disabled: !inside }),
      row("to", "trimEnd", $t`End at the playhead`, "]", { disabled: !inside }),
      ...(chosen.some((y) => !y.line) ? [row("copy", "copy", $t`Duplicate`, `${CMD}D`)] : []),
    ] },
    { id: "look", items: [
      ...(moves ? [row("moves", "zoomIn", $t`Movement`, undefined, { items: [...MOTIONS.map(([id, icon, name]) => row(`move:${id}`, icon, name)), row("move:", "x", $t`No movement`)] })] : []),
      ...(chosen.every(hasSpeed) ? [row("speed", "speed", $t`Speed`, chosen.every((y) => y.speed === x.speed) ? speedName(x.speed ?? 1) : undefined, { items: SPEEDS.map((v) => row(`speed:${v}`, "speed", speedName(v))) })] : []),
      ...(chosen.every(canCross) ? [row("ways", "wayFade", $t`Transition into this`, undefined, { items: WAYS.map(([k, icon, name]) => row(`way:${k}`, icon, name)) })] : []),
      ...(pictures ? [row("fill", "fit", $t`Fill the frame again`)] : []),
      ...(sounds.length ? [row("mute", sounds[0]!.muted ? "stream0" : "mute", sounds[0]!.muted ? $t`Sound on` : $t`Mute`)] : []),
      ...(act.lock && one?.file.kind === "scene" ? [row("lock", "lock", act.lock.on ? $t`Let the agent change it` : $t`Lock it so the agent can't change it`, "K")] : []),
    ] },
    ...(over ? [{ id: "layer", items: [
      row("order", "layers", $t`Order`, undefined, { items: [row("order:front", "front", $t`To the front`, `${MORE}]`), row("order:forward", "forward", $t`Forward|layer`, `${CMD}]`), row("order:backward", "backward", $t`Backward`, `${CMD}[`), row("order:back", "back", $t`To the back`, `${MORE}[`)] }),
      ...(one ? [row("row:hidden", one.hidden ? "eye" : "hidden", one.hidden ? $t`Show this row` : $t`Hide this row`), row("row:locked", one.locked ? "unlock" : "lock", one.locked ? $t`Unlock this row` : $t`Lock this row`)] : []),
    ] }] : []),
    { id: "end", items: [row("delete", "trash", $t`Delete`, DELETE, { danger: true })] },
  ].filter((s) => s.items.length) : [
    { id: "add", items: [row("write", "text", $t`Write on the picture`, "T", { disabled: !files }), ...(act.caption ? [row("caption", "captions", $t`Captions`)] : [])] },
    { id: "back", items: [row("undo", "undo", $t`Undo`, `${CMD}Z`, { disabled: !act.undo }), row("redo", "redo", $t`Redo`, WINDOWS ? "Ctrl Y" : "⇧⌘Z", { disabled: !act.redo })] },
    { id: "view", items: [row("all", "row", $t`Select everything`, `${CMD}A`, { disabled: !files }), row("fit", "fit", $t`Show the whole video`, undefined, { disabled: !files })] },
  ]
  const run = (id: string) => {
    const ids = [...editor().picked]
    if (id.startsWith("move:")) return void edit({ do: "animate", ids, ...(id === "move:" ? {} : { motion: id.slice(5) as Motion }) })
    if (id.startsWith("speed:")) return void playAt(chosen, +id.slice(6))
    if (id.startsWith("way:")) return void crossTo(chosen, id.slice(4) as Way)
    if (id.startsWith("order:")) return order(id.slice(6) as Parameters<typeof order>[0])
    if (id.startsWith("row:") && one) { const k = id.slice(4) as "hidden" | "locked"; return void edit({ do: "row", track: one.track, row: one.row, [k]: !one[k] }) }
    const does: Record<string, () => unknown> = {
      split: act.split, from: () => trimTo("start", act.at()), to: () => trimTo("end", act.at()), copy: duplicate, fill: () => fillAgain(chosen), mute: () => set({ muted: !sounds[0]!.muted }), lock: () => act.lock?.change(), delete: remove,
      write: act.write, caption: () => act.caption?.(), undo: () => act.undo?.(), redo: () => act.redo?.(), all: act.selectAll, fit: act.fit,
    }
    void does[id]?.()
  }
  return <Menu openOn="contextmenu" aria-label={x ? $t`This part` : $t`Timeline`} trigger={cloneElement(children, { onContextMenu: open })} items={items} onSelect={(i) => run(i.id)} />
}
