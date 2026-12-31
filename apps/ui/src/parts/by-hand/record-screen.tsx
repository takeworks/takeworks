// Record the screen: a button beside the files, and one line about what is going on
import { useState } from "react"
import { Button } from "@/components/ui/knowns/button"
import { Popover } from "@/components/ui/knowns/popover"
import { indexAt, placedNow } from "@/lib/editor"
import { serverText } from "@/lib/format"
import { $t } from "@/lib/i18n"
import type { PlayClock } from "@/lib/playback-clock"
import { askScreen, type ScreenState } from "@/lib/screen"
import { FPS } from "@/lib/timeline"
import { Icon } from "../icon"

export function RecordButton({ video, clock, screen }: { video: string; clock: PlayClock; screen: ScreenState }) {
  const [open, setOpen] = useState(false), [sound, setSound] = useState(true), [voice, setVoice] = useState(false), busy = !!screen.state && screen.state !== "failed" && screen.state !== "kept"
  if (!screen.available) return null
  if (screen.state === "recording" && screen.video === video) return <Button size="sm" variant="secondary" type="button" icon={<Icon n="stop" />} aria-label={$t`Stop recording`} data-tip={$t`Stop recording`} onClick={() => void askScreen({ do: "stop" })} />
  const start = (kind: "window" | "screen") => { setOpen(false); clock.a.pause(); void askScreen({ do: "start", video, kind, sound, voice, index: indexAt(placedNow(), clock.t * FPS) }) }
  return <Popover open={open && !busy} onOpenChange={setOpen} align="end" className="heRecord" aria-label={$t`Record the screen`}
    trigger={<Button size="sm" variant="secondary" type="button" loading={busy} icon={<Icon n="screen" />} aria-label={$t`Record the screen`} data-tip={$t`Record the screen`} />}>
    <b>{$t`Record the screen`}</b>
    <label className="heMute"><input type="checkbox" checked={sound} onChange={(e) => setSound(e.target.checked)} />{$t`Sound of the computer`}</label>
    <label className="heMute"><input type="checkbox" checked={voice} onChange={(e) => setVoice(e.target.checked)} />{$t`My voice`}</label>
    <p>{$t`A bar with Stop stays until you end it. Where you click is kept for the zoom, what you type is not.`}</p>
    <div className="heKinds">
      <Button size="sm" variant="secondary" type="button" icon={<Icon n="window" />} onClick={() => start("window")}>{$t`A window`}</Button>
      <p>{$t`Next, point at the window and press “Share This Window”.`}</p>
      <Button size="sm" variant="secondary" type="button" icon={<Icon n="display" />} onClick={() => start("screen")}>{$t`Whole screen`}</Button>
      <p>{$t`Next, press “Share” with the name of the screen, at its top right.`}</p>
    </div>
  </Popover>
}

/** Why it did not work or what is missing in it, and the way to the switch in the settings of the system. */
export function RecordProblem({ video, screen }: { video: string; screen: ScreenState }) {
  if (screen.video !== video) return null
  const close = <button type="button" className="gh sm" onClick={() => void askScreen({ do: "forget" })}>{$t`Close`}</button>
  if (screen.state === "kept") return <div className="heNote_"><div className="heFail" role="status"><p>{screen.what === "missing" ? $t`The sound of the computer was not recorded.` : $t`The sound of the computer is silent in this recording, although a program had its sound running.`}</p>{close}</div></div>
  if (screen.state !== "failed") return null
  const says = screen.what === "old" ? $t`Recording the screen needs macOS 14 or later.`
    : screen.what === "wrong" ? $t`The picture was not what you chose, so nothing was recorded. Try again.`
    : screen.what === "file" ? (screen.problem && serverText(screen.problem)) || $t`The recording could not be saved.`
    : screen.what === "voice" ? (screen.refused ? $t`macOS does not let TakeWorks use the microphone. Turn it on in System Settings, or record without your voice. If it is on already, turn it off and on again.` : $t`The microphone could not be used.`)
    : screen.refused ? $t`macOS does not let TakeWorks record the screen. Turn it on in System Settings and open TakeWorks again. After an update it can look turned on and still not work: then remove TakeWorks from that list and record again.` : $t`The screen could not be recorded. Try again.`
  return <div className="heNote_"><div className="heFail" role="alert"><p>{says}</p>
    <div className="heAnswer">{screen.refused && <button type="button" className="sub sm" onClick={() => void askScreen({ do: "settings", what: screen.what })}>{$t`Open System Settings`}</button>}{close}</div></div></div>
}
