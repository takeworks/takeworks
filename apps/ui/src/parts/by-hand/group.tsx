// A part of the panel that folds. Closed, it says what is not as usual in it
import { useId, useState, type ReactNode } from "react"
import { $t } from "@/lib/i18n"
import { Icon } from "../icon"

/** Which ones are open. They stay so when something else is selected. */
const open = new Set(["movement"])

export function Group({ id, name, value, reset, children }: { id: string; name: string; /** what is not as usual, in a few words. Empty: everything is */ value: string; /** back to usual */ reset?: () => unknown; children: ReactNode }) {
  const [isOpen, setOpen] = useState(open.has(id)), body = useId()
  const fold = () => { if (isOpen) open.delete(id); else open.add(id); setOpen(!isOpen) }
  return <section className="heGroup" data-open={isOpen ? "" : undefined}>
    <h3><button type="button" aria-expanded={isOpen} aria-controls={body} onClick={fold}><Icon n="chevron" /><span>{name}</span>{!isOpen && value && <small>{value}</small>}</button>
      {value && reset && <button type="button" className="gh sq" data-tip={$t`Back to usual`} aria-label={$t`${name}: back to usual`} onClick={() => void reset()}><Icon n="undo" /></button>}</h3>
    {isOpen && <div id={body}>{children}</div>}
  </section>
}
