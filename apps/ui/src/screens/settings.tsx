// Settings: pages on the left, one subject at a time on the right
import { ReportButton } from "@/parts/problem-report"
import { useLayoutEffect, useRef, useState, type ComponentProps, type ReactNode } from "react"
import { SegmentedControl } from "@/components/ui/knowns/segmented-control"
import { animate } from "@/lib/motion"
import { ASPECTS, aspectName } from "@/lib/aspect"
import { WINDOWS } from "@/lib/platform"
import { showFolder, size, useStorage } from "@/lib/storage"
import { go, call, patch, loadTemplates, useStore } from "@/lib/store"
import { templateType } from "@/lib/templates"
import type { Settings } from "@/lib/types"
import { setTheme, currentTheme, type Theme } from "@/lib/theme"
import { $t, LANG, setLang, type Lang } from "@/lib/i18n"
import { Gap } from "@/parts/common"
import { Effect } from "@/parts/effect"
import { Icon } from "@/parts/icon"
import { AgentList, ItemList, stillMissing, SettingRow, KeyInput, useMachineCheck, hasEnglishVoice } from "@/parts/setup"
import { UpdateRows } from "@/parts/update-notice"
import { McpSection } from "@/parts/mcp"
import { Toggle } from "@/parts/toggle"
import { TemplatePicture } from "@/parts/template-picture"
import { VoiceGallery, VoicePack, hasVietnameseVoice } from "@/parts/voice-gallery"

export const LANGUAGES = [{ value: "en", label: "English" }, { value: "vi", label: "Tiếng Việt" }]
export const changeLang = (n: string) => void call("settings", { lang: n }).then(() => setLang(n as Lang), () => {})

const Page = ({ title, about, children }: { title: string; about?: string; children: ReactNode }) => <><header><h1>{title}</h1>{about && <p>{about}</p>}</header>{children}</>
const Block = ({ name, about, children }: { name?: string; about?: ReactNode; children: ReactNode }) => <section>{name && <h2>{name}</h2>}{about && <p className="set-about">{about}</p>}{children}</section>

/** A small window drawn in the theme's own colours. */
const ThemePicture = ({ dark }: { dark: boolean }) => <span className={`theme-picture${dark ? " dark" : ""}`}><i /><span><i /><i /><b /></span></span>

function General({ c }: { c: Settings | null }) {
  const [theme, set] = useState<Theme>(currentTheme), shared = useStore((s) => s.shared), lines = shared.rules.length + (shared.who ? 1 : 0)
  const themes: [Theme, string, ReactNode][] = [["system", $t`System`, <><ThemePicture dark={false} /><ThemePicture dark /></>], ["light", $t`Light`, <ThemePicture dark={false} />], ["dark", $t`Dark`, <ThemePicture dark />]]
  return (
    <Page title={$t`General`}>
      <Block name={$t`Appearance`}><div className="theme-tiles" role="group" aria-label={$t`Appearance`}>{themes.map(([k, name, picture]) =>
        <button type="button" key={k} aria-pressed={theme === k} data-kind={k} onClick={() => { setTheme(k); set(k) }}><span className="theme-frame">{picture}</span><span>{name}{theme === k && <Icon n="tick" />}</span></button>)}</div></Block>
      <Block><div className="settingsBlock_">
        <SettingRow name={$t`Language`} captions={$t`The app and how the agent talks to you. Videos follow the language of your idea.`} hand={<SegmentedControl size="sm" aria-label={$t`Language`} options={LANGUAGES} value={c?.lang ?? document.documentElement.lang} onValueChange={changeLang} />} />
        <SettingRow name={$t`Your style`} captions={lines ? $t`${lines} thing(s) the agent follows in every video` : $t`Write down what the agent should follow in every video`} hand={<button type="button" className="sub sm" onClick={() => { patch({ libraryTab: "style" }); go("video") }}>{lines ? $t`Edit` : $t`Add`}</button>} />
        <SettingRow name={$t`Setup guide`} captions={$t`Go through it again: look, agent, voice`} hand={<button type="button" className="sub sm" onClick={() => go("welcome")}>{$t`Open`}</button>} />
        {c?.menu_bar !== undefined && <SettingRow name={$t`Menu bar icon`} captions={$t`See how a video is coming along, even with the window closed`} hand={<Toggle enabled={c.menu_bar} name={$t`Menu bar icon`} change={(menu_bar) => void call("settings", { menu_bar }).catch(() => {})} />} />}
      </div></Block>
    </Page>
  )
}

function NewVideos() {
  const [aspect, setAspect] = useState(() => (ASPECTS[localStorage.skAspect] ? (localStorage.skAspect as string) : "9x16")), [usual, setUsual] = useState<string>(localStorage.skTemplate ?? ""), templates = useStore((s) => s.templates)
  const loaded = useRef(false)
  useLayoutEffect(() => { if (!loaded.current) { loaded.current = true; void loadTemplates() } }, [])
  const pickAspect = (k: string) => { localStorage.skAspect = k; setAspect(k) }
  const pickTemplate = (slug: string) => { if (slug) localStorage.skTemplate = slug; else delete localStorage.skTemplate; setUsual(slug) }
  return (
    <Page title={$t`Video defaults`} about={$t`Where every video starts. You can still change it for a single video.`}>
      <Block name={$t`Frame`}><div className="aspect-tiles" role="group" aria-label={$t`Frame`}>{Object.entries(ASPECTS).map(([k, a]) =>
        <button type="button" key={k} aria-pressed={aspect === k} onClick={() => pickAspect(k)}><span className="aspect-shape"><i style={{ aspectRatio: `${a.w}/${a.h}`, [a.h >= a.w ? "height" : "width"]: "100%" }} /></span><b>{aspectName(k)}</b><small>{a.about}</small></button>)}</div></Block>
      <Block name={$t`Usual skill`} about={$t`The idea box opens with this skill. A project with its own skill keeps it.`}>
        <div className="usual-grid" role="group" aria-label={$t`Usual skill`}>
          <button type="button" aria-pressed={!templates.some((m) => m.slug === usual)} onClick={() => pickTemplate("")}><span className="usual-none">{$t`Let the agent choose`}</span><b>{$t`No skill`}</b><small>{$t`To suit each idea`}</small></button>
          {templates.map((m) => <button type="button" key={m.slug} aria-pressed={m.slug === usual} onClick={() => pickTemplate(m.slug)}><span><TemplatePicture m={m} /></span><b>{m.name}</b><small>{templateType(m)}</small></button>)}
        </div>
      </Block>
    </Page>
  )
}

function Voice({ c, install, runInstall }: { c: Settings } & Pick<ReturnType<typeof useMachineCheck>, "install" | "runInstall">) {
  const [editKey, setEditKey] = useState(false)
  const [language, setLanguage] = useState<string>(location.hash.endsWith("/vi") || (hasVietnameseVoice(c) && !hasEnglishVoice(c)) ? "vi" : LANG)
  const vi = language === "vi"
  return (
    <Page title={$t`Voice`} about={$t`Set up a free voice for each language. Your video follows the language of your idea.`}>
      <Block>
        <div className="voiceLanguages"><SegmentedControl aria-label={$t`Video language`} options={LANGUAGES} value={language} onValueChange={setLanguage} /></div>
        <VoicePack c={c} vietnamese={vi} install={install} runInstall={runInstall} />
        {!vi && hasEnglishVoice(c) && <VoiceGallery key={String(c.has_key)} current={c.english_voice} />}
      </Block>
      <Block><div className="settingsBlock_"><SettingRow head={<Effect n="eleven" />} name="ElevenLabs" captions={c.has_key ? $t`Saved on this computer. A one-minute video uses about 350 credits.` : $t`Optional. Adds ElevenLabs voices, paid with your credits.`}
        hand={!editKey && <button type="button" className="sub sm" onClick={() => setEditKey(true)}>{c.has_key ? $t`Change key` : $t`Add key`}</button>}>
        {editKey && <KeyInput enough={() => setEditKey(false)} done={() => setEditKey(false)} />}
      </SettingRow></div></Block>
    </Page>
  )
}

function ThisMac({ c, version: busy, probe, install, runInstall }: ReturnType<typeof useMachineCheck> & { c: Settings }) {
  const d = useStorage(), [all, setAll] = useState(false), missing = c.checks.filter((m) => !m.installed), used = d ? d.videos + d.library : 0, most = d?.largest[0]?.bytes || 1
  return (
    <Page title={$t`This computer`}>
      {d !== null && <Block name={$t`Storage`}>{!d ? <p className="dim" role="status">{$t`Measuring storage`}</p> : <div className="settingsBlock_ storage">
        <div className="storage-head"><p><b>{size(used)}</b> {$t`used by TakeWorks`}</p><p>{$t`${size(d.free)} free on this computer`}</p>
          <span className="storage-bar" aria-hidden="true"><i style={{ flexGrow: Math.max(d.videos / (used + d.free), 0.012) }} /><i style={{ flexGrow: Math.max(d.library / (used + d.free), 0.006) }} /><i style={{ flexGrow: d.free / (used + d.free) }} /></span></div>
        <SettingRow head={<i className="storage-dot" />} name="Video" captions={size(d.videos)} hand={<button type="button" className="sub sm" onClick={() => showFolder("videos")}>{$t`Open folder`}</button>} />
        <SettingRow head={<i className="storage-dot two" />} name={$t`Your footage, music and skills`} captions={size(d.library)} hand={<button type="button" className="sub sm" onClick={() => showFolder("library")}>{$t`Open folder`}</button>} />
      </div>}</Block>}
      {!!d?.largest.length && <Block name={$t`Largest videos`}><ul className="heaviest">{d.largest.map((v) => <li key={v.id}><button type="button" onClick={() => go("v/" + v.id)}><span>{v.name}</span><i aria-hidden="true"><s style={{ width: `${(v.bytes / most) * 100}%` }} /></i><small>{size(v.bytes)}</small></button></li>)}</ul></Block>}
      <Block name={$t`Video tools`}><div className="settingsBlock_">
        <SettingRow name={missing.length ? $t`${missing.length} missing` : $t`All ${c.checks.length} installed`} captions={$t`Free tools the app uses to record, film and export`}
          hand={<><button type="button" className="gh sm" disabled={busy} onClick={probe}>{busy ? $t`Checking` : $t`Check again`}</button><button type="button" className="sub sm" aria-expanded={all} onClick={() => setAll(!all)}>{all ? $t`Collapse` : $t`Show all`}</button></>} />
        <ItemList ds={missing} install={install} work={runInstall} />
        <Gap open={all}><ItemList ds={c.checks.filter((m) => m.installed)} install={install} work={runInstall} /></Gap>
      </div></Block>
    </Page>
  )
}

const CMD = WINDOWS ? "Ctrl" : "⌘", SHIFT_CMD = WINDOWS ? ["Ctrl", "Shift"] : ["⇧", "⌘"], ALT = WINDOWS ? "Alt" : "⌥", DEL = WINDOWS ? "Del" : "⌫", REDO = WINDOWS ? ["Ctrl", "Y"] : ["⇧", "⌘", "Z"]
const KEYS: [string, [string[], string][]][] = [
  [$t`Anywhere in a video`, [[["Tab"], $t`Switch between Chat and Studio`], [["Space"], $t`Play or pause`], [[CMD, $t`Scroll`], $t`Zoom the picture, then drag to move it`], [["B"], $t`Hold to see it before the edit`], [["Esc"], $t`Close or deselect`]]],
  [$t`In Chat`, [[["Enter"], $t`Send`], [["Shift", "Enter"], $t`New line`], [["↑"], $t`Bring back an earlier message`], [["#"], $t`Insert skill`], [["@"], $t`Mention an older video or file`], [["C"], $t`Point at something in the picture`], [["←", "→"], $t`Back or forward one frame (with Shift: one second)`], [["F"], $t`Enlarge the video`]]],
  [$t`In Studio`, [
    [[CMD, "Z"], $t`Undo`], [REDO, $t`Redo`],
    [["S"], $t`Split at the playhead`], [["["], $t`Start at the playhead`], [["]"], $t`End at the playhead`],
    [["T"], $t`Write on the picture`], [[CMD, "D"], $t`Duplicate`], [[DEL], $t`Delete`], [[CMD, "A"], $t`Select everything`],
    [[CMD, "]"], $t`Forward|layer`], [[CMD, "["], $t`Backward`], [[...SHIFT_CMD, "]"], $t`To the front`], [[...SHIFT_CMD, "["], $t`To the back`],
    [["←", "→"], $t`Back or forward one frame (with Shift: one second)`], [[ALT, "←", "→"], $t`Nudge selected item by one frame (with Shift: one second)`],
    [["↑", "↓"], $t`Previous or next scene`], [["Home", "End"], $t`Start or end of the video`],
    [["-", "+"], $t`Zoom the timeline out or in`], [[CMD, $t`Scroll`], $t`Zoom the timeline at the pointer`],
    [[CMD, $t`Drag`], $t`Move or trim without snapping`], [["Shift", $t`Click`], $t`Select more than one item`],
    [["I"], $t`Mark the start of a part to edit`], [["O"], $t`Mark the end of a part to edit`],
    [["C"], $t`Circle something for the agent`], [["K"], $t`Lock the current scene`],
    [[$t`Right click`], $t`Open the menu on the timeline or picture`],
  ]],
  [$t`On the picture`, [
    [["←", "→", "↑", "↓"], $t`Move the selected item (with Shift: farther)`],
    [["Shift", $t`Drag`], $t`Keep straight or snap angle`],
    [[CMD, "Enter"], $t`Finish editing text`],
    [["Enter"], $t`Finish cropping`],
  ]],
]
const Shortcuts = () => <Page title={$t`Shortcuts`}>{KEYS.map(([name, L]) => <Block key={name} name={name}><dl className="settingsBlock_ keys">{L.map(([k, about]) => <div key={about}><dt>{about}</dt><dd>{k.map((x, i) => <kbd key={i}>{x}</kbd>)}</dd></div>)}</dl></Block>)}</Page>

const LINKS = [["https://takeworks.app", "takeworks.app"], ["https://takeworks.app/link/discord", "Discord"], ["https://howznguyen.dev", "howznguyen.dev"], ["https://takeworks.app/link/x", "@takeworksapp"]] as const
function About({ c }: { c: Settings | null }) {
  const link = (i: number, name: string, about: string) => <SettingRow name={name} captions={about} hand={<a className="sub sm" href={LINKS[i]![0]} target="_blank" rel="noreferrer">{LINKS[i]![1]}<Icon n="out" /></a>} />
  return (
    <Page title={$t`About TakeWorks`} about={$t`Type a sentence, get a finished video, on your own computer.`}>
      <Block><div className="settingsBlock_"><UpdateRows c={c} /></div></Block>
      <Block name={$t`Help`}><div className="settingsBlock_">
        {link(0, $t`Website`, $t`What TakeWorks does, with sample videos`)}
        <SettingRow name={$t`Report a problem`} captions={$t`Review diagnostics or prepare a GitHub issue`} hand={<ReportButton />} />
        {link(1, $t`Questions and problems`, $t`Ask, report a bug or suggest an idea`)}
        {link(3, "X", $t`News and new versions`)}
      </div></Block>
      <Block name={$t`Developer`}><div className="settingsBlock_">
        {link(2, "howznguyen", $t`The person who makes TakeWorks`)}
      </div></Block>
      <Block name={$t`Privacy`}><div className="settingsBlock_">
        {typeof c?.count_use === "boolean" && <SettingRow name={$t`Count app opens`} captions={$t`Once an hour while you use it, the app reports its version and whether this is a Mac or a PC. The server also sees the time and your city, never who you are or your videos.`} hand={<Toggle enabled={c.count_use} name={$t`Count app opens`} change={(count_use) => void call("settings", { count_use }).catch(() => {})} />} />}
      </div></Block>
    </Page>
  )
}

export function SettingsScreen() {
  const check = useMachineCheck(), { c } = check, asked = useStore((s) => s.settingsPage), body = useRef<HTMLDivElement>(null)
  const agent = c?.agents.find((a) => a.id === c.agent)
  const pages: { id: string; icon: ComponentProps<typeof Icon>["n"]; name: string; hint?: string; alert?: boolean }[] = [
    { id: "general", icon: "sliders", name: $t`General` }, { id: "video", icon: "wand", name: $t`Video defaults` },
    { id: "agent", icon: "chat", name: "Agent", hint: agent?.name, alert: !!agent && !agent.signed_in }, { id: "voice", icon: "mic", name: $t`Voice`, alert: !!c && !(LANG === "vi" ? hasVietnameseVoice(c) : hasEnglishVoice(c)) },
    { id: "tools", icon: "link", name: $t`Tools and connections` }, { id: "mac", icon: "laptop", name: $t`This computer`, alert: !!c && stillMissing(c).length > 0 }, { id: "keys", icon: "keyboard", name: $t`Shortcuts` }, { id: "about", icon: "info", name: $t`About` },
  ]
  const page = pages.some((p) => p.id === asked) ? asked : "general"
  useLayoutEffect(() => { body.current?.closest(".start")?.scrollTo(0, 0); animate(body.current, [{ opacity: 0, transform: "translateY(6px)" }, {}]) }, [page])
  const waiting = <p className="dim" role="status">{$t`Checking this computer`}</p>
  return (
    <div className="start center settings">
      <div>
        <nav aria-label={$t`Settings`}><b>{$t`Settings`}</b>{pages.map((p) => <button type="button" key={p.id} aria-current={p.id === page ? "page" : undefined} onClick={() => go("settings/" + p.id)}><Icon n={p.icon} /><span>{p.name}</span>{p.alert ? <i className="cd" role="img" aria-label={$t`Needs attention`} /> : p.hint && <small>{p.hint}</small>}</button>)}</nav>
        <div className="set-body" ref={body}>
          {page === "general" ? <General c={c} /> : page === "video" ? <NewVideos /> : page === "keys" ? <Shortcuts /> : page === "about" ? <About c={c} /> : !c ? waiting
            : page === "agent" ? <Page title="Agent" about={$t`Install and sign in to the CLI for your chosen agent, or use an API key without a CLI.`}><AgentList c={c} /></Page>
              : page === "voice" ? <Voice c={c} install={check.install} runInstall={check.runInstall} />
                : page === "tools" ? <Page title={$t`Tools and connections`} about={$t`Give the agent more tools, or let other apps ask TakeWorks for a video.`}><McpSection /></Page>
                  : <ThisMac {...check} c={c} />}
        </div>
      </div>
    </div>
  )
}
