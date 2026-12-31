// A second copy of the page an agent drew. Two of its scenes are only seen together while one goes over into the other
import type { ManualEdit } from "@/lib/types"
import type { Size } from "@/lib/look"

export class Twin {
  readonly box = document.createElement("div")
  /** what is moved with the scene */ readonly moved = document.createElement("div")
  private readonly page = document.createElement("iframe")
  private t = 0
  isReady = false
  constructor(readonly url: string, private readonly size: Size, private edits: ManualEdit[], private readonly changed: () => void) {
    this.box.className = "heTwin"
    this.page.setAttribute("sandbox", "allow-scripts"); this.page.setAttribute("aria-hidden", "true"); this.page.tabIndex = -1
    Object.assign(this.page.style, { width: `${size.w}px`, height: `${size.h}px` })
    this.page.src = url
    this.moved.append(this.page); this.box.append(this.moved)
    addEventListener("message", this.hear)
  }
  private readonly hear = (e: MessageEvent) => {
    if (e.source !== this.page.contentWindow || !(e.data as { ready?: number } | null)?.ready) return
    this.post({ edits: this.edits }); this.post({ t: this.t })
    this.isReady = true; this.changed()
  }
  private post(m: unknown) { this.page.contentWindow?.postMessage(m, "*") }
  /** What was changed by hand is seen in it too. */
  edit(edits: ManualEdit[]) { if (edits === this.edits) return; this.edits = edits; if (this.isReady) this.post({ edits }) }
  /** Shows this second of the page. */
  at(t: number) { if (t === this.t) return; this.t = t; if (this.isReady) this.post({ t }) }
  show(yes: boolean) {
    if (yes) this.page.style.transform = `scale(${this.box.clientWidth / this.size.w})`
    this.box.toggleAttribute("data-on", yes && this.isReady)
  }
  close() { removeEventListener("message", this.hear); this.box.remove() }
}
