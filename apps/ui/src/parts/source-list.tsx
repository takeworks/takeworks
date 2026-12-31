// The narration has a source number next to each sentence. Hover or focus a number to see the passage in the original article, click to open the article.
import { useEffect, useId, useMemo, useRef, useState } from "react"
import { createPortal } from "react-dom"
import { domain } from "@/lib/format"
import { appear } from "@/lib/motion"
import { notify, work } from "@/lib/store"
import type { Citation, Video } from "@/lib/types"
import { $t } from "@/lib/i18n"

type Source = Citation["sources"][number]
const safeArea = (u: string) => (/^https?:/.test(u) ? u : undefined)

function NumberBox({ n, number }: { n: Source; number: number }) {
  const [o, setCell] = useState<{ x: number; y: number; up: boolean } | null>(null), a = useRef<HTMLAnchorElement>(null), id = useId()
  const open = () => { const r = a.current!.getBoundingClientRect(), up = r.bottom + 190 > innerHeight; setCell({ x: Math.max(8, Math.min(innerWidth - 328, r.left - 20)), y: up ? innerHeight - r.top + 6 : r.bottom + 6, up }) }
  useEffect(() => { if (!o) return; const f = () => setCell(null); addEventListener("scroll", f, { capture: true, passive: true }); return () => removeEventListener("scroll", f, true) }, [o])
  return <>
    <a className="citeMark_" ref={a} href={safeArea(n.url)} target="_blank" rel="noreferrer noopener" aria-label={$t`Source ${number}: ${n.title}`} aria-describedby={o ? id : undefined}
      onPointerEnter={open} onPointerLeave={() => setCell(null)} onFocus={open} onBlur={() => setCell(null)} onKeyDown={(e) => { if (e.key === "Escape") setCell(null) }}>{number}</a>
    {o && createPortal(<div className="sourceCard_" id={id} role="tooltip" ref={(e) => { if (e) appear(e) }} style={{ left: o.x, [o.up ? "bottom" : "top"]: o.y }}><small>{domain(n.url)}</small><b>{n.title}</b><q>{n.passage}</q></div>, document.body)}
  </>
}

export function SourceList({ p }: { p: Video }) {
  const { T, ds } = useMemo(() => {
    const T = new Map(p.citations?.map((t) => [t.sentence, t])), ds: Source[] = []
    for (const s of p.script) for (const n of T.get(s)?.sources ?? []) if (!ds.some((x) => x.url === n.url)) ds.push(n)
    return { T, ds }
  }, [p.citations, p.script])
  const leftover = p.script.filter((s) => !T.has(s)).length, within = p.script.filter((s) => T.get(s)?.needs && !T.get(s)!.sources.length).length
  const copy = async () => { try { await navigator.clipboard.writeText($t`Sources:
` + ds.map((n, i) => `${i + 1}. ${n.title}\n${n.url}`).join("\n")); notify($t`Source list copied`) } catch { notify($t`Could not copy`) } }
  return (
    <div className="citations">
      <ol>{p.script.map((s, i) => { const t = T.get(s); return (
        <li key={i}>{s}{t?.sources.map((n) => <NumberBox key={n.url} n={n} number={ds.findIndex((x) => x.url === n.url) + 1} />)}{t?.needs && !t.sources.length && <em>{$t`no source yet`}</em>}</li>
      ) })}</ol>
      {ds.length > 0 && <ol className="readList_">{ds.map((n, i) => <li key={n.url}><i>{i + 1}</i><a href={safeArea(n.url)} target="_blank" rel="noreferrer noopener">{n.title}</a><span>{domain(n.url)}</span></li>)}</ol>}
      <footer>
        <small role="status">{p.citing ? $t`Matching each line with its sources` : leftover ? $t`${leftover} line(s) not matched yet` : within ? $t`${within} factual line(s) without a source. Check them yourself` : $t`Every line that needs a source has one`}</small>
        {!p.citing && leftover > 0 && <button type="button" className="sub sm" onClick={() => work("citations")}>{$t`Match sources`}</button>}
        {ds.length > 0 && <button type="button" className="gh sm" onClick={copy}>{$t`Copy sources`}</button>}
      </footer>
    </div>
  )
}
