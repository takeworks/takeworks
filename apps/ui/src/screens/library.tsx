// Library: all videos, or the videos of one project
import { useEffect, useMemo, useRef, useState, type PointerEvent } from "react"
import { Button } from "@/components/ui/knowns/button"
import { mmss } from "@/lib/format"
import { reducedMotion, N, leave, still } from "@/lib/motion"
import { hasTimeline, patch, go, useStore, goHome } from "@/lib/store"
import { aspectOf, aspectStyle, aspectName } from "@/lib/aspect"
import { SegmentedControl } from "@/components/ui/knowns/segmented-control"
import { VideoMenu } from "@/parts/video-menu"
import type { VideoBrief } from "@/lib/types"
import { Icon } from "@/parts/icon"
import { List } from "@/parts/common"
import { ChannelStyle } from "@/parts/channel-style"
import { ProjectBox } from "@/parts/project-box"
import { FootageTab } from "@/parts/footage"
import { $t, EN, LANG } from "@/lib/i18n"

/** Big cell in the bento: in every group of 11 videos, the first portrait video with an image is enlarged. */
function bigCell(ds: VideoBrief[]) {
  const r = new Set<string>()
  for (let i = 0; i < ds.length; i += 11) { const p = ds.slice(i, i + 11).find((x) => x.picture && cellStyle(x) === "read"); if (p && ds.length > 4) r.add(p.id) }
  return r
}
const cellStyle = (p: VideoBrief) => { const k = aspectOf(p), t = k.w / k.h; return t > 1.5 ? "landscape" : t >= 1 ? "square" : "read" }
const StatusLine = ({ p }: { p: VideoBrief }) => <>{p.error && !p.needs_user ? <span className="again"><Icon n="renew" />{$t`Stopped halfway`}</span> : p.waiting || p.error ? <><i className="cd" />{$t`Waiting for your pick`}</> : p.running ? hasTimeline(p) ? $t`Exporting` : $t`Agent working` : p.done ? mmss(p.duration ?? 0) : p.by_hand ? $t`Empty` : $t`Stopped`}</>
const rightAway = (t?: number) => (t ? new Date(t * 1000).toLocaleDateString(LANG, { day: "numeric", month: "short", year: "numeric" }) : "")
function VideoRow({ p, openProject, ref }: { p: VideoBrief; openProject?: string; ref?: React.Ref<HTMLElement> }) {
  return <VideoMenu p={p}><div className="bd_" role="row" tabIndex={0} ref={ref as React.Ref<HTMLDivElement>} onClick={() => go("v/" + p.id)} onKeyDown={(e) => { if (e.key === "Enter" && e.target === e.currentTarget) go("v/" + p.id) }}>
    <span role="cell"><i style={aspectStyle(p)}>{p.picture && <img src={`/p/${p.id}/shots/${p.picture}?${p.version}`} alt="" loading="lazy" />}</i><b>{p.name}</b></span>
    <span role="cell">{openProject}</span><span role="cell">{aspectName(p.aspect)}</span><span role="cell"><StatusLine p={p} /></span><span role="cell">{rightAway(p.created)}</span>
  </div></VideoMenu>
}

/** Files for every project have their own page, so only a project has a Footage tab. */
const TABS = [["video", "Video"], ["footage", "Footage"], ["style", $t`Style|group`]] as const

export function Library() {
  const DS = useStore((s) => s.ds), openProject = useStore((s) => s.openProject), d = useStore((s) => s.projectList.find((x) => x.id === s.openProject)), tab = useStore((s) => (s.libraryTab === "footage" && !s.openProject ? "video" : s.libraryTab)), [manual_edits, setEdit] = useState(false)
  const DA = useStore((s) => s.projectList), [kind, setKind] = useState(() => (localStorage.skLibraryKind === "ds" ? "ds" : "bento"))
  const tabs = TABS.filter(([v]) => v !== "footage" || openProject)
  const changeKind = (v: string) => { localStorage.skLibraryKind = v; setKind(v) }
  const ds = useMemo(() => (openProject ? DS.filter((p) => p.project === openProject) : DS), [DS, openProject]), volume = useMemo(() => bigCell(ds), [ds])
  return (
    <div className="start center"><div className="tv_">
      <header>
        <div><h1>{d?.name ?? $t`All videos`}</h1><p>{$t`${ds.length} video(s)`}</p></div>
        {tab === "video" && ds.length > 0 && <SegmentedControl size="sm" aria-label={$t`View|layout`} value={kind} onValueChange={changeKind} options={[{ value: "bento", label: "", icon: <Icon n="grid" />, ariaLabel: "Bento", title: "Bento" }, { value: "ds", label: "", icon: <Icon n="row" />, ariaLabel: $t`List`, title: $t`List` }]} />}
        {d && <Button variant="secondary" size="sm" onClick={() => setEdit(true)}>{$t`Rename`}</Button>}
        <Button size="sm" icon={<Icon n="plus" />} onClick={goHome}>{$t`New video`}</Button>
      </header>
      <div className="tab_" role="tablist" aria-label={d?.name ?? $t`All videos`} onKeyDown={(e) => { if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return; e.preventDefault(); const T = tabs.map(([v]) => v), v = T[(T.indexOf(tab) + (e.key === "ArrowRight" ? 1 : T.length - 1)) % T.length]; patch({ libraryTab: v }); e.currentTarget.querySelector<HTMLElement>(`#tk-${v}`)?.focus() }}>
        {tabs.map(([v, name]) => <button key={v} id={`tk-${v}`} role="tab" aria-selected={tab === v} tabIndex={tab === v ? 0 : -1} onClick={() => patch({ libraryTab: v })}>{v === "video" && EN ? "Videos" : name}</button>)}
      </div>
      {tab === "footage" ? <FootageTab key={d?.id ?? "*"} d={d} /> : tab === "style" ? <ChannelStyle key={d?.id ?? "*"} d={d} /> : ds.length > 0 ? kind === "ds" ? <div className="videoTable_" role="table" aria-label={$t`All videos`}>
          <div className="bh_" role="row"><span role="columnheader">{$t`Name|video`}</span><span role="columnheader">Project</span><span role="columnheader">{$t`Frame|short`}</span><span role="columnheader">{$t`Length`}</span><span role="columnheader">{$t`Created`}</span></div>
          <List ds={ds} lock={(p) => p.id} go={leave}>{(p) => <VideoRow p={p} openProject={DA.find((x) => x.id === p.project)?.name} />}</List></div>
        : <div className="ben_"><div><List ds={ds} lock={(p) => p.id} go={leave}>{(p) => <VideoCard p={p} volume={volume.has(p.id)} />}</List></div></div>
        : <p className="tvr_">{d ? $t`No videos in this project yet` : $t`No videos yet`}</p>}
      {manual_edits && d && <ProjectBox d={d} done={() => setEdit(false)} />}
    </div></div>
  )
}

/** Video card: hover to play, move sideways to scrub, stop moving and it plays on from there. */
function VideoCard({ p, volume, ref }: { p: VideoBrief; volume?: boolean; ref?: React.Ref<HTMLElement> }) {
  const [running, setRunning] = useState(false), [shown, setShown] = useState(false)
  const v = useRef<HTMLVideoElement>(null), td = useRef<HTMLElement>(null), seek = useRef({ x0: 0, current: false, waiting: null as number | null, h: 0 }), offTimer = useRef(0)
  useEffect(() => {
    if (!running) return
    let raf = 0
    const e = v.current!, o = seek.current
    e.muted = true
    e.play().catch(() => {})
    const draw = () => {
      const D = e.duration || p.duration || 1
      if (o.waiting !== null && !e.seeking && e.readyState) { e.currentTime = o.waiting; o.waiting = null }
      td.current?.style.setProperty("--p", ((o.waiting ?? e.currentTime) / D || 0).toFixed(4))
      raf = requestAnimationFrame(draw)
    }
    draw()
    return () => { cancelAnimationFrame(raf); clearTimeout(o.h); clearTimeout(offTimer.current); e.removeAttribute("src") }
  }, [running])
  const signed_in = (e: PointerEvent) => {
    if (p.mp4 == null || e.pointerType === "touch" || reducedMotion.matches) return
    clearTimeout(offTimer.current)
    seek.current = { x0: e.clientX, current: false, waiting: null, h: 0 }
    if (running) { setShown(true); v.current?.play().catch(() => {}) } else setRunning(true)
  }
  const go_ = (e: PointerEvent<HTMLElement>) => {
    const o = seek.current, x = v.current
    if (!x || (!o.current && Math.abs(e.clientX - o.x0) < 8)) return
    if (!o.current) { o.current = true; x.pause() }
    const r = e.currentTarget.getBoundingClientRect(), D = x.duration || p.duration || 1
    o.waiting = Math.max(0, Math.min(D - 0.05, ((e.clientX - r.left) / r.width) * D))
    clearTimeout(o.h)
    const cx = e.clientX
    o.h = window.setTimeout(() => { o.current = false; o.x0 = cx; x.play().catch(() => {}) }, 320)
  }
  const out = () => { if (!running) return; clearTimeout(seek.current.h); setShown(false); v.current?.pause(); offTimer.current = window.setTimeout(() => setRunning(false), still() ? 0 : N.normal) }
  return (
    <VideoMenu p={p}><button className="vc" data-o={volume ? "volume" : cellStyle(p)} style={aspectStyle(p)} ref={ref as React.Ref<HTMLButtonElement>} onClick={() => go("v/" + p.id)} onPointerEnter={signed_in} onPointerLeave={out}>
      <span className="kh" data-low={(aspectStyle(p) as Record<string, number>)["--ti"]! >= 1 ? "" : undefined} onPointerMove={go_}>
        {p.picture ? <img src={`/p/${p.id}/shots/${p.picture}?${p.version}`} alt="" loading="lazy" /> : null}
        {running && <><video ref={v} className={shown ? "shown" : ""} src={`/p/${p.id}/${p.id}.mp4?${p.mp4}`} muted loop playsInline onLoadedData={() => setShown(true)} /><i ref={td} className={`td${shown ? " shown" : ""}`} /></>}
      </span>
      <b>{p.name}</b>
      <small><StatusLine p={p} /></small>
    </button></VideoMenu>
  )
}
