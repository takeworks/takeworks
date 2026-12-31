// Words on the picture. A double click types in them
import { useLayoutEffect, useRef, type CSSProperties } from "react"
import { edit, editor, setEditor, sketch } from "@/lib/editor"
import { scaleOf, useChoices, usePicture } from "@/lib/lettering"
import type { Placed } from "@/lib/timeline"
import type { Video } from "@/lib/types"
import { $t } from "@/lib/i18n"
import { Lying, type LayerProps } from "./layers"

/** A text as it is in the finished file. The one before stays until the new one is there. */
export function Written(all: LayerProps) {
  const { p, x, canWrite } = all, t = x.text!, pic = usePicture(p, t)
  if (!pic) return null
  // while its size changes, the picture it had is made larger until the sharp one arrives
  const by = t.size / pic.size
  return <Lying {...all} size={{ w: pic.w * by, h: pic.h * by }} type={() => { if (canWrite && !x.locked) setEditor({ typing: x.id }) }}>{(opacity) => <img src={pic.url} alt={t.words} draggable={false} style={{ opacity }} />}</Lying>
}

/** The same text with the same font, to type in. */
export function Typing({ p, x }: { p: Video; x: Placed }) {
  const t = x.text!, choices = useChoices(), field = useRef<HTMLDivElement>(null), font = choices?.fonts.find((f) => f.font === t.font)
  useLayoutEffect(() => {
    const e = field.current!
    e.textContent = t.words
    e.focus({ preventScroll: true })
    getSelection()?.selectAllChildren(e)
    const id = x.id
    return () => { // it ends however it is left: with Escape, a click somewhere else, or another selection
      const words = readWords(e)
      if (words && words !== t.words) void edit({ do: "set", ids: [id], words }); else sketch(null)
    }
  }, [])
  const size = (n: number) => `calc(${(n * t.size * scaleOf(p)).toFixed(3)} * var(--unit))`, edge = t.outline ? 0.075 : 0
  const style: CSSProperties = {
    left: `${(x.x ?? 0.5) * 100}%`, top: `${(x.y ?? 0.5) * 100}%`, maxWidth: `${t.width * 100}%`, fontFamily: `"tw-${t.font}", BVN`, fontWeight: font?.weight ?? 400, fontSize: size(1), lineHeight: (choices?.line ?? 1.24) * (t.leading ?? 1), letterSpacing: `${t.spacing ?? 0}em`, color: t.color, textAlign: t.align,
    ...(t.background ? { background: t.background, borderRadius: size(0.22), padding: `${size(0.16)} ${size(0.34)}` } : { padding: size(edge) }),
    ...(t.outline && { WebkitTextStroke: `${size(2 * edge)} ${t.outline}`, paintOrder: "stroke fill" }),
    ...(t.shadow && { [t.background ? "boxShadow" : "textShadow"]: `0 ${size(0.05)} ${size(0.12)} ${t.shadow}b3` }),
  }
  return <div ref={field} className="heTyping" contentEditable="plaintext-only" suppressContentEditableWarning role="textbox" aria-multiline="true" aria-label={$t`Text on the picture`} spellCheck={false} style={style} onInput={(e) => { const words = readWords(e.currentTarget); if (words) sketch({ words }, [x.id]) }}
    onPointerDown={(e) => e.stopPropagation()} onClick={(e) => e.stopPropagation()} onBlur={() => { if (editor().typing === x.id) setEditor({ typing: null }) }}
    onKeyDown={(e) => { if (e.nativeEvent.isComposing) return; if (e.key === "Escape" || (e.key === "Enter" && (e.metaKey || e.ctrlKey))) { e.preventDefault(); e.stopPropagation(); setEditor({ typing: null }) } }} />
}
/** What was typed. A window may put an empty line at the end of it. */
const readWords = (e: HTMLElement) => (e.textContent ?? "").replace(/\u00a0/g, " ").trim()

