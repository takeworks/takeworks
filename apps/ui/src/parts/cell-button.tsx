// Round buttons in the message box: the buttons and tooltips are from Knowns UI
import type { ReactNode, Ref } from "react"
import { Button, type ButtonProps } from "@/components/ui/knowns/button"
import { Kbd } from "@/components/ui/knowns/kbd"
import { Tooltip } from "@/components/ui/knowns/tooltip"

/** music: the tooltip on hover. If no aria-label is given, the tooltip is used as well. */
export function CellButton({ music, shortcut, ...x }: ButtonProps & { music: string; shortcut?: string; ref?: Ref<HTMLButtonElement> }) {
  const button = <Button variant="ghost" size="sm" aria-label={x.children ? undefined : music} {...x} />
  return <Tooltip content={shortcut ? <span className="flex items-center gap-1.5">{music}<Kbd size="sm">{shortcut}</Kbd></span> : music as ReactNode}>{button}</Tooltip>
}
