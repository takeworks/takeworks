// Edit a video by its words: click to seek, drag to mark a stretch, Backspace to cut, double-click a word to fix it, Cmd+F to find.
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type PointerEvent as Press } from "react"
import { cutWords, edit, fixWords, hearWords, stopCaptions } from "@/lib/editor"
import { mmss, serverText } from "@/lib/format"
import { $t } from "@/lib/i18n"
import { WINDOWS } from "@/lib/platform"
import { useTimeValue, type PlayClock } from "@/lib/playback-clock"
import { FPS } from "@/lib/timeline"
import type { Video } from "@/lib/types"
import {
  activeWordAt,
  cutSeconds,
  findMatches,
  groupSentences,
  otherOccurrences,
  type CutOut,
  type CutSpan,
  type SpokenWord,
  type WordFix,
  type WordsView,
} from "@/lib/words"
import { Icon } from "../icon"
import { useMachineCheck } from "../setup"
import { mb } from "./look"
import "./word-cut.css"

type Preview = null | "silences" | "fillers"
type Offer = { was: string; text: string; fixes: WordFix[] } | null
const CMD = WINDOWS ? "Ctrl " : "⌘"

export function WordsPanel({ p, clock, seek }: { p: Video; clock: PlayClock; seek: (picture: number) => void }) {
  const w = p.words, c = p.captioning
  if (!w) return null

  // Drawn videos: voice is generated for scenes, not filmed footage.
  if (w.drawn || !p.by_hand) {
    return (
      <div className="heLook heBegin wcPanel">
        <header><b>{$t`Words`}</b></header>
        <p className="heHint">{$t`The voice in a drawn video is not footage, so words cannot be cut here.`}</p>
      </div>
    )
  }

  const running = !!c?.state.running, step = c?.state.step ?? "", file = c?.state.file ?? "", problem = c?.state.problem ?? ""
  const progress = running && (
    <div className="heFail" role="status">
      <p>{step === "Listening" && file ? $t`Listening to “${file}”` : serverText(step) || $t`Starting`}</p>
      <button type="button" className="gh sq" data-tip={$t`Stop|job`} aria-label={$t`Stop|job`} onClick={() => void stopCaptions()}><Icon n="stop" /></button>
    </div>
  )
  const failed = !running && problem && <p className="heFail" role="alert">{serverText(problem)}</p>

  if (!w.words.length && !w.cut_out.length) {
    return (
      <div className="heLook heBegin wcPanel">
        <header><b>{$t`Words`}</b><small>{$t`Delete words to cut the video`}</small></header>
        {progress}{failed}
        {!running && (w.files
          ? <HearButton w={w} />
          : <p className="heHint">{$t`Nobody speaks on this timeline yet. Add a clip with speech.`}</p>)}
        <p className="heHint">{$t`The app listens on this computer. Nothing is sent anywhere, and no agent is needed.`}</p>
      </div>
    )
  }

  return <TranscriptBody p={p} w={w} clock={clock} seek={seek} running={running} progress={progress} failed={failed} />
}

function HearButton({ w }: { w: WordsView }) {
  if (!w.can_listen) return <InstallModel />
  return <button type="button" className="primary" onClick={() => void hearWords()}>{$t`Hear the words`}</button>
}

function InstallModel() {
  const { c, install, runInstall } = useMachineCheck(), need = c?.checks.find((x) => x.id === "transcribe"), state = install.transcribe, isHere = !!need?.installed, was = useRef(isHere)
  useEffect(() => { if (isHere && !was.current) void hearWords(); was.current = isHere }, [isHere])
  if (!need) return null
  if (isHere) return <button type="button" className="primary" onClick={() => void hearWords()}>{$t`Hear the words`}</button>
  if (state?.st === "running") return <div className="heFail" role="status"><p>{$t`Getting the speech model, ${state.total ? Math.round((state.done / state.total) * 100) : 0}%`}</p><button type="button" className="gh sq" data-tip={$t`Stop|job`} aria-label={$t`Stop|job`} onClick={() => void runInstall("transcribe", true)}><Icon n="stop" /></button></div>
  return <div className="heFail"><p>{$t`To hear speech the app needs a model once, about ${mb((need.install?.mb ?? 76) * 1e6)}. It stays on this computer.`}</p>{state?.st === "failed" && <p role="alert">{serverText(state.jobs)}</p>}<button type="button" className="primary" onClick={() => void runInstall("transcribe")}>{$t`Get the model`}</button></div>
}

/** Inline input replacing a single word while correcting it. */
function WordEditor({ word, save, cancel }: { word: SpokenWord; save: (text: string) => void; cancel: () => void }) {
  const [val, setVal] = useState(word.text)
  const box = useRef<HTMLInputElement>(null)
  const done = useRef(false)
  useLayoutEffect(() => { box.current!.focus({ preventScroll: true }); box.current!.select() }, [])

  const finish = (keep: boolean) => {
    if (done.current) return
    done.current = true
    if (keep) save(val)
    else cancel()
  }

  return (
    <input
      ref={box}
      className="wcEdit"
      value={val}
      size={Math.max(2, val.length + 1)}
      maxLength={120}
      spellCheck={false}
      aria-label={$t`Correct word “${word.text}”`}
      onChange={(e) => setVal(e.target.value)}
      onPointerDown={(e) => e.stopPropagation()}
      onClick={(e) => e.stopPropagation()}
      onBlur={() => finish(true)}
      onKeyDown={(e) => {
        e.stopPropagation()
        if (e.nativeEvent.isComposing || e.keyCode === 229) return
        if (e.key === "Enter") { e.preventDefault(); finish(true) }
        else if (e.key === "Escape") { e.preventDefault(); finish(false) }
      }}
    />
  )
}

function TranscriptBody({
  p, w, clock, seek, running, progress, failed,
}: {
  p: Video; w: WordsView; clock: PlayClock; seek: (picture: number) => void; running: boolean; progress: React.ReactNode; failed: React.ReactNode
}) {
  const sentences = useMemo(() => groupSentences(w), [w])
  const fillers = useMemo(() => w.words.filter((x) => x.filler), [w.words])
  const [sel, setSel] = useState<[number, number] | null>(null)
  const [preview, setPreview] = useState<Preview>(null)
  const [editing, setEditing] = useState<number | null>(null)
  const [offer, setOffer] = useState<Offer>(null)
  const [findOpen, setFindOpen] = useState(false)
  const [query, setQuery] = useState("")
  const [matchIdx, setMatchIdx] = useState(0)
  const flow = useRef<HTMLDivElement>(null)
  const searchBox = useRef<HTMLInputElement>(null)
  const drag = useRef<{ anchor: number; moved: boolean } | null>(null)

  const now = useTimeValue(clock, () => activeWordAt(w.words, Math.floor(clock.t * FPS + 0.001)))

  const matches = useMemo(() => (findOpen ? findMatches(w.words, query) : []), [findOpen, w.words, query])
  const activeMatch = matches.length ? matches[Math.min(matchIdx, matches.length - 1)]! : null
  const matchedSet = useMemo(() => {
    const s = new Set<number>()
    for (const m of matches) for (let i = m.startIdx; i <= m.endIdx; i++) s.add(i)
    return s
  }, [matches])

  // Clear selection/edit if the timeline changed after a cut, fix, or undo.
  useEffect(() => { setSel(null); setEditing(null) }, [p.timeline?.revision])
  useEffect(() => {
    if (preview === "silences" && !w.silences.length) setPreview(null)
    if (preview === "fillers" && !fillers.length) setPreview(null)
  }, [preview, w.silences.length, fillers.length])

  // Cmd/Ctrl+F opens Find while the Words panel is mounted.
  const openFind = () => {
    setPreview(null)
    setOffer(null)
    setEditing(null)
    setFindOpen(true)
    requestAnimationFrame(() => { searchBox.current?.focus({ preventScroll: true }); searchBox.current?.select() })
  }
  const closeFind = () => {
    setFindOpen(false)
    setQuery("")
    setMatchIdx(0)
    flow.current?.focus({ preventScroll: true })
  }
  useEffect(() => {
    const onKey = (e: globalThis.KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && !e.altKey && e.code === "KeyF") {
        e.preventDefault(); e.stopPropagation()
        openFind()
      }
    }
    addEventListener("keydown", onKey, true)
    return () => removeEventListener("keydown", onKey, true)
  }, [])

  const jumpToMatch = (idx: number, list = matches) => {
    if (!list.length) return
    const wrapped = ((idx % list.length) + list.length) % list.length
    setMatchIdx(wrapped)
    const target = list[wrapped]!
    const word = w.words[target.startIdx]
    if (!word) return
    seek(word.start)
    requestAnimationFrame(() => {
      flow.current?.querySelector<HTMLElement>(`[data-wi="${target.startIdx}"]`)?.scrollIntoView({ block: "nearest" })
    })
  }

  const changeQuery = (next: string) => {
    setQuery(next)
    const found = findMatches(w.words, next)
    setMatchIdx(0)
    if (found.length) jumpToMatch(0, found)
  }

  // Follow the spoken word while playing, unless dragging, searching, or editing.
  useEffect(() => {
    if (now < 0 || drag.current || editing !== null || findOpen) return
    const el = flow.current?.querySelector<HTMLElement>(`[data-wi="${now}"]`)
    if (el) el.scrollIntoView({ block: "nearest" })
  }, [now, editing, findOpen])

  const range = sel ? [Math.min(sel[0], sel[1]), Math.max(sel[0], sel[1])] as const : null

  const togglePreview = (mode: "silences" | "fillers") => {
    setSel(null)
    setOffer(null)
    setEditing(null)
    setPreview((cur) => {
      const next = cur === mode ? null : mode
      if (next) {
        requestAnimationFrame(() => {
          const selector = next === "silences" ? ".wcPause.wcPrev" : ".wcToken.wcPrev"
          flow.current?.querySelector<HTMLElement>(selector)?.scrollIntoView({ block: "nearest" })
          flow.current?.focus({ preventScroll: true })
        })
      }
      return next
    })
  }

  const cutSelection = async () => {
    if (!range) return
    const first = w.words[range[0]], last = w.words[range[1]]
    if (!first || !last) return
    setSel(null)
    setOffer(null)
    await cutWords([{ start: first.start, end: last.end }])
  }

  const confirmPreview = async () => {
    if (!preview) return
    const spans: CutSpan[] = preview === "silences"
      ? w.silences.map((s) => ({ start: s.cut_start, end: s.cut_end }))
      : fillers.map((f) => ({ start: f.start, end: f.end }))
    setPreview(null)
    if (spans.length) await cutWords(spans)
  }

  const commitEdit = async (index: number, raw: string) => {
    setEditing(null)
    const word = w.words[index]
    const next = raw.replace(/\s+/g, " ").trim()
    if (!word || !next || next === word.text) return
    const others = otherOccurrences(w.words, { media: word.media, file_at: word.file_at, was: word.text, text: next })
    const ok = await fixWords([{ media: word.media, at: word.file_at, was: word.text, text: next }])
    if (ok && others.length) setOffer({ was: word.text, text: next, fixes: others })
    else setOffer(null)
  }

  const applyOffer = async () => {
    if (!offer) return
    const fixes = offer.fixes
    setOffer(null)
    await fixWords(fixes)
  }

  const restore = async (cut: CutOut) => {
    const item = p.timeline?.items.find((x) => x.id === cut.before)
    if (!item) return
    setOffer(null)
    await edit({ do: "trim", id: item.id, from: item.from, length: cut.to - item.from })
  }

  const wordFromPoint = (x: number, y: number): number | null => {
    const el = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-wi]")
    return el ? Number(el.dataset.wi) : null
  }

  const pressWord = (e: Press, index: number) => {
    if (e.button !== 0) return
    e.preventDefault()
    setPreview(null)
    setOffer(null)
    setEditing(null)
    flow.current?.focus({ preventScroll: true })
    if (e.shiftKey && sel) {
      setSel([sel[0], index])
      seek(w.words[index]!.start)
      return
    }
    drag.current = { anchor: index, moved: false }
    setSel([index, index])
    seek(w.words[index]!.start)

    const a = new AbortController(), o = { signal: a.signal }
    addEventListener("pointermove", (m) => {
      if (!drag.current) return
      const over = wordFromPoint(m.clientX, m.clientY)
      if (over !== null) {
        if (over !== drag.current.anchor) drag.current.moved = true
        setSel([drag.current.anchor, over])
      }
    }, o)
    const done = () => { drag.current = null; a.abort() }
    addEventListener("pointerup", done, o)
    addEventListener("pointercancel", done, o)
  }

  const keyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.metaKey || e.ctrlKey || e.altKey || editing !== null) return
    if (e.key === "Escape") {
      if (preview || sel || offer || findOpen) {
        e.preventDefault(); e.stopPropagation()
        setPreview(null); setSel(null); setOffer(null)
        if (findOpen) closeFind()
      }
      return
    }
    if ((e.key === "Backspace" || e.key === "Delete") && (range || preview)) {
      e.preventDefault(); e.stopPropagation()
      if (preview) void confirmPreview()
      else void cutSelection()
      return
    }
    if (e.key === "Enter" && preview) {
      e.preventDefault(); e.stopPropagation()
      void confirmPreview()
      return
    }
    if ((e.key === "ArrowLeft" || e.key === "ArrowRight") && w.words.length) {
      e.preventDefault(); e.stopPropagation()
      const dir = e.key === "ArrowRight" ? 1 : -1
      const curEnd = sel ? sel[1] : Math.max(0, now)
      const next = Math.max(0, Math.min(w.words.length - 1, curEnd + dir))
      setPreview(null)
      setOffer(null)
      setSel(e.shiftKey && sel ? [sel[0], next] : [next, next])
      seek(w.words[next]!.start)
    }
  }

  const previewInfo = useMemo(() => {
    if (preview === "silences") {
      const frames = w.silences.reduce((n, s) => n + (s.cut_end - s.cut_start), 0)
      return {
        label: w.silences.length === 1 ? $t`1 long silence` : $t`${w.silences.length} long silences`,
        time: cutSeconds(frames),
      }
    }
    if (preview === "fillers") {
      const frames = fillers.reduce((n, f) => n + (f.end - f.start), 0)
      return {
        label: fillers.length === 1 ? $t`1 filler word` : $t`${fillers.length} filler words`,
        time: cutSeconds(frames),
      }
    }
    return null
  }, [preview, w.silences, fillers])

  const selInfo = useMemo(() => {
    if (!range) return null
    const first = w.words[range[0]], last = w.words[range[1]]
    if (!first || !last) return null
    const count = range[1] - range[0] + 1
    return {
      label: count === 1 ? $t`1 word` : $t`${count} words`,
      time: cutSeconds(last.end - first.start),
    }
  }, [range, w.words])

  const silenceTip = w.silences.length
    ? $t`Shorten long silences (> 0.7 s)`
    : $t`No long silences found`
  const fillerTip = fillers.length
    ? $t`Remove filler words (um, uh, ừm, à, ờ)`
    : $t`No filler words found`

  return (
    <div className="wcPanel">
      <div className="wcTools" role="toolbar" aria-label={$t`Cut by words`}>
        <button
          type="button"
          className="gh sq"
          data-tip={silenceTip}
          aria-label={$t`Shorten long silences`}
          aria-pressed={preview === "silences"}
          disabled={!w.silences.length || running}
          onClick={() => togglePreview("silences")}
        >
          <Icon n="silence" />
        </button>
        <button
          type="button"
          className="gh sq"
          data-tip={fillerTip}
          aria-label={$t`Remove filler words`}
          aria-pressed={preview === "fillers"}
          disabled={!fillers.length || running}
          onClick={() => togglePreview("fillers")}
        >
          <Icon n="filler" />
        </button>
        <button
          type="button"
          className="gh sq"
          data-tip={$t`Find a word`}
          data-shortcut={`${CMD}F`}
          aria-label={$t`Find a word`}
          aria-pressed={findOpen}
          onClick={() => (findOpen ? closeFind() : openFind())}
        >
          <Icon n="find" />
        </button>
        {w.missing > 0 && !running && (
          <button
            type="button"
            className="gh sq"
            data-tip={w.missing === 1 ? $t`Listen to 1 more clip` : $t`Listen to ${w.missing} more clips`}
            aria-label={$t`Listen to more clips`}
            onClick={() => void hearWords()}
          >
            <Icon n="mic" />
          </button>
        )}
        <span className="wcMeta">
          {w.silences.length > 0 || fillers.length > 0
            ? [w.silences.length && $t`${w.silences.length} pauses`, fillers.length && $t`${fillers.length} fillers`].filter(Boolean).join(" · ")
            : $t`${w.words.length} words`}
        </span>
      </div>

      {findOpen && (
        <div className="wcFind" role="search" aria-label={$t`Find a word`}>
          <input
            ref={searchBox}
            type="search"
            value={query}
            placeholder={$t`Find a word`}
            aria-label={$t`Find a word`}
            spellCheck={false}
            onChange={(e) => changeQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.nativeEvent.isComposing || e.keyCode === 229) return
              if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); closeFind() }
              else if (e.key === "Enter") { e.preventDefault(); e.stopPropagation(); jumpToMatch(matchIdx + (e.shiftKey ? -1 : 1)) }
            }}
          />
          {query.trim() && (
            <small>{matches.length ? `${Math.min(matchIdx, matches.length - 1) + 1}/${matches.length}` : "0/0"}</small>
          )}
          <button type="button" className="gh sq" data-tip={$t`Previous match`} data-shortcut="⇧↵" aria-label={$t`Previous match`} disabled={!matches.length} onClick={() => jumpToMatch(matchIdx - 1)}><Icon n="up" /></button>
          <button type="button" className="gh sq" data-tip={$t`Next match`} data-shortcut="↵" aria-label={$t`Next match`} disabled={!matches.length} onClick={() => jumpToMatch(matchIdx + 1)}><Icon n="down" /></button>
          <button type="button" className="gh sq" data-tip={$t`Close search`} data-shortcut="Esc" aria-label={$t`Close search`} onClick={closeFind}><Icon n="x" /></button>
        </div>
      )}

      {(progress || failed) && <div className="heNote_">{progress}{failed}</div>}

      {previewInfo && (
        <div className="wcBanner" role="region" aria-label={$t`Preview cut`}>
          <span>{previewInfo.label}<small>−{previewInfo.time}</small></span>
          <button type="button" className="gh sq wcGo" data-tip={$t`Cut marked parts`} aria-label={$t`Cut marked parts`} onClick={() => void confirmPreview()}><Icon n="cut" /></button>
          <button type="button" className="gh sq" data-tip={$t`Cancel`} aria-label={$t`Cancel`} onClick={() => setPreview(null)}><Icon n="x" /></button>
        </div>
      )}

      {!previewInfo && selInfo && (
        <div className="wcBanner" role="region" aria-label={$t`Selected words`}>
          <span>{selInfo.label}<small>−{selInfo.time}</small></span>
          <button type="button" className="gh sq wcGo" data-tip={$t`Cut selected words`} data-shortcut="⌫" aria-label={$t`Cut selected words`} onClick={() => void cutSelection()}><Icon n="cut" /></button>
          <button type="button" className="gh sq" data-tip={$t`Clear selection`} aria-label={$t`Clear selection`} onClick={() => setSel(null)}><Icon n="x" /></button>
        </div>
      )}

      {!previewInfo && !selInfo && offer && (
        <div className="wcBanner" role="region" aria-label={$t`Correct everywhere`}>
          <span>
            {offer.fixes.length === 1
              ? $t`Fix 1 other “${offer.was}” → “${offer.text}”?`
              : $t`Fix ${offer.fixes.length} others “${offer.was}” → “${offer.text}”?`}
          </span>
          <button type="button" className="gh sq wcGo" data-tip={$t`Fix all`} aria-label={$t`Fix all`} onClick={() => void applyOffer()}><Icon n="tick" /></button>
          <button type="button" className="gh sq" data-tip={$t`Dismiss`} aria-label={$t`Dismiss`} onClick={() => setOffer(null)}><Icon n="x" /></button>
        </div>
      )}

      <div className="wcFlow" ref={flow} tabIndex={0} role="region" aria-label={$t`Transcript`} onKeyDown={keyDown}>
        {sentences.map((s, si) => (
          <div className="wcSentence" key={`${s.start}-${si}`}>
            <button
              type="button"
              className="wcTime"
              tabIndex={-1}
              data-tip={$t`Click to go here. Double-click to select sentence`}
              aria-label={$t`Go to ${mmss(s.start / FPS)}`}
              onClick={() => seek(s.start)}
              onDoubleClick={() => {
                if (s.firstWord >= 0 && s.lastWord >= s.firstWord) {
                  setPreview(null)
                  setOffer(null)
                  setEditing(null)
                  setSel([s.firstWord, s.lastWord])
                  flow.current?.focus({ preventScroll: true })
                }
              }}
            >
              {mmss(s.start / FPS)}
            </button>
            <div className="wcProse">
              {s.entries.map((entry, ei) => {
                if (entry.kind === "word") {
                  const i = entry.index, word = entry.word
                  if (editing === i) {
                    return (
                      <span key={`w-${i}`}>
                        <WordEditor
                          word={word}
                          save={(text) => void commitEdit(i, text)}
                          cancel={() => { setEditing(null); flow.current?.focus({ preventScroll: true }) }}
                        />{" "}
                      </span>
                    )
                  }
                  const isSel = !!range && i >= range[0] && i <= range[1]
                  const isPreview = preview === "fillers" && word.filler
                  const isMatchNow = !!activeMatch && i >= activeMatch.startIdx && i <= activeMatch.endIdx
                  const isMatch = !isMatchNow && matchedSet.has(i)
                  const cls = [
                    "wcToken",
                    word.filler && "wcFill",
                    isMatch && "wcMatch",
                    i === now && "wcNow",
                    isMatchNow && "wcMatchNow",
                    isSel && "wcSel",
                    isPreview && "wcPrev",
                  ].filter(Boolean).join(" ")
                  return (
                    <span key={`w-${i}`}>
                      <span
                        className={cls}
                        data-wi={i}
                        data-now={i === now ? "" : undefined}
                        data-sel={isSel ? "" : undefined}
                        data-filler={word.filler ? "" : undefined}
                        data-preview={isPreview ? "" : undefined}
                        onPointerDown={(e) => pressWord(e, i)}
                        onDoubleClick={(e) => {
                          e.stopPropagation()
                          setPreview(null)
                          setOffer(null)
                          setSel(null)
                          setEditing(i)
                        }}
                      >
                        {word.text}
                      </span>{" "}
                    </span>
                  )
                }
                if (entry.kind === "silence") {
                  const { silence } = entry
                  const total = cutSeconds(silence.end - silence.start)
                  const left = cutSeconds((silence.end - silence.start) - (silence.cut_end - silence.cut_start))
                  const isPreview = preview === "silences"
                  return (
                    <button
                      key={`s-${silence.start}-${ei}`}
                      type="button"
                      tabIndex={-1}
                      className={isPreview ? "wcPause wcPrev" : "wcPause"}
                      data-preview={isPreview ? "" : undefined}
                      data-tip={isPreview ? $t`Will shorten from ${total} to ${left}` : $t`Pause of ${total}`}
                      aria-label={$t`Pause of ${total}`}
                      onClick={() => seek(silence.start)}
                    >
                      {isPreview ? `${total}→${left}` : total}
                    </button>
                  )
                }
                const { cut } = entry
                return (
                  <button
                    key={`c-${cut.before}-${cut.from}-${ei}`}
                    type="button"
                    className="wcCut"
                    data-tip={$t`Cut out. Click to bring back`}
                    aria-label={$t`Bring back: ${cut.words.join(" ")}`}
                    onClick={() => void restore(cut)}
                  >
                    {cut.words.join(" ")}
                  </button>
                )
              })}
            </div>
          </div>
        ))}
      </div>
    </div>
  )
}
