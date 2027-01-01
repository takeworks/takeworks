// Voices as cards: press play to hear one, press the card to use it
import { useMemo, useState } from "react"
import { englishOnly, useVoices, useSample, voiceBars, chooseVoice } from "@/lib/voices"
import type { EnglishVoice, Settings } from "@/lib/types"
import { $t, voiceNote } from "@/lib/i18n"
import { ItemList, SettingRow, type useMachineCheck } from "./setup"
import { Icon } from "./icon"

export function VoiceBars({ id, count = 28, part = 0 }: { id: string; count?: number; part?: number }) {
  const bars = useMemo(() => voiceBars(id, count), [id, count])
  return <span className="voice-bars" aria-hidden="true">{bars.map((h, i) => <i key={i} className={part > i / count ? "heard" : ""} style={{ height: `${h}%` }} />)}</span>
}

export function VoiceCard({ v, chosen, playing, part, choose, play }: { v: EnglishVoice; chosen: boolean; playing: boolean; part: number; choose: () => void; play: () => void }) {
  const about = voiceNote(v.about)
  return (
    <li className="voice-card" data-chosen={chosen || undefined}>
      <button type="button" className="voice-play" disabled={!v.preview} aria-label={playing ? $t`Stop ${v.name}` : $t`Listen to ${v.name}`} onClick={play}><Icon n={playing ? "stop" : "play"} /></button>
      <button type="button" className="voice-pick" aria-pressed={chosen} onClick={choose}>
        <span><b>{v.name}</b>{chosen && <Icon n="tick" />}</span><small title={about}>{about}</small><VoiceBars id={v.id} part={playing ? part : 0} />
      </button>
    </li>
  )
}

type Source = "all" | "machine" | "account"
export function VoiceGallery({ current }: { current: string }) {
  const { voices: all, error, load } = useVoices(), voices = all && englishOnly(all), foreign = all?.find((v) => v.id === current && v.other), sample = useSample(), [q, setQ] = useState(""), [source, setSource] = useState<Source>("all")
  if (error) return <div className="set-note"><small className="errorText_" role="alert">{error}</small><button type="button" className="sub sm" onClick={load}>{$t`Try again`}</button></div>
  if (!voices) return <ul className="voice-grid" aria-busy="true" aria-label={$t`Loading voices`}>{Array.from({ length: 6 }, (_, i) => <li key={i} className="voice-card waiting" />)}</ul>
  const words = q.toLowerCase().split(/\s+/).filter(Boolean), both = voices.some((v) => v.machine) && voices.some((v) => !v.machine)
  const shown = voices.filter((v) => (source === "all" || (source === "machine") === !!v.machine) && words.every((w) => `${v.name} ${voiceNote(v.about)}`.toLowerCase().includes(w)))
  // the voice in use is also shown first, so nobody has to look for it in a long list
  const inUse = voices.length > 8 && !words.length && source === "all" ? all!.filter((v) => v.id === current) : []
  const groups: [string, EnglishVoice[]][] = [[$t`In use`, inUse], [$t`On this computer, free`, shown.filter((v) => v.machine)], [$t`ElevenLabs, uses credits`, shown.filter((v) => !v.machine && !v.other)]]
  return <>
    {foreign && <p className="voice-warn"><i className="cd" />{$t`${foreign.name} is not an English voice, so English videos will sound off. Pick a voice below to change it.`}</p>}
    {voices.length > 8 && <div className="set-filter">
      <label><Icon n="find" /><input type="search" value={q} placeholder={$t`Find a voice: female, young, British…`} aria-label={$t`Find a voice`} onChange={(e) => setQ(e.target.value)} /></label>
      {both && <div className="chips" role="group" aria-label={$t`Voice source`}>{([["all", $t`All`], ["machine", $t`Free`], ["account", "ElevenLabs"]] as const).map(([k, t]) => <button type="button" key={k} aria-pressed={source === k} onClick={() => setSource(k)}>{t}</button>)}</div>}
    </div>}
    {!shown.length && <p className="set-empty">{$t`No voice matches`}</p>}
    {groups.filter(([, L]) => L.length).map(([name, L]) => <div key={name} className="voice-group"><h3>{name}</h3><ul className="voice-grid">{L.map((v) =>
      <VoiceCard key={v.id} v={v} chosen={v.id === current} playing={sample.playing === v.id} part={sample.part} play={() => sample.toggle(v)} choose={() => { if (v.id !== current) void chooseVoice(v.id) }} />)}</ul></div>)}
  </>
}

export const vietnameseNarrator = { id: "free", name: "Thiện Minh" }
export const hasVietnameseVoice = (c: Settings) => c.checks.some((m) => m.id === "vietnamese" && m.installed)

type PackProps = { c: Settings; vietnamese: boolean } & Pick<ReturnType<typeof useMachineCheck>, "install" | "runInstall">

/** Installation and voice choice are separate. A Vietnamese pack has one built-in narrator. */
export function VoicePack({ c, vietnamese, install, runInstall }: PackProps) {
  const pack = c.checks.find((m) => m.id === (vietnamese ? "vietnamese" : "english"))
  if (!pack) return <p role="status" className="dim">{$t`Checking this computer`}</p>
  return <div className="settingsBlock_ voicePack">
    {pack.installed ? <SettingRow head={<Icon n="mic" />}
      name={vietnamese ? vietnameseNarrator.name : $t`English voices`}
      captions={vietnamese ? $t`Free on this computer. Used automatically for Vietnamese videos unless the project specifies another voice.` : $t`Play a sample, then select a voice for new English videos.`}
      hand={<span role="status" className="packReady"><Icon n="tick" />{$t`Ready`}</span>} />
      : <ItemList ds={[pack]} install={install} work={runInstall} />}
  </div>
}
