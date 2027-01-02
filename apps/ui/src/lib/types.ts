// Data the server returns (app/server.py)
import type { CaptionLine, Captioning } from "./captions"
import type { Paths } from "./moves"
import type { Key } from "./moves"
import type { Crossing, Timeline } from "./timeline"
import type { WordsView } from "./words"

export type StepName = "sources" | "transcribe" | "script" | "voice" | "visuals" | "check" | "export"
export interface Step { st: "" | "running" | "done" | "stopped"; jobs: [string, number][]; started?: number; ended?: number }
export interface Note { a: number; b?: number; x?: number; y?: number; /** size of the circled area, with x and y at its middle */ w?: number; h?: number; text: string; k?: string; /** the element in the picture that the note refers to */ item?: string; /** how the person knows it */ name?: string; /** where it was made, and where it is shown */ view?: ViewMode; /** second of the cut video, where that is another one than on the page */ at?: number; /** a stretch of a cut video: the bits of the page and the files it is made of */ parts?: Omit<Note, "text">[] }
export type FieldKind = "text" | "number" | "choice" | "colour" | "seconds" | "file" | "files" | "groups"
export interface ChoiceOption { value: string; label: string; label_vi?: string }
export interface Field { key: string; label: string; label_vi?: string; type: FieldKind; help?: string; default?: unknown; required?: boolean; accept?: string[]; min?: number; max?: number; min_items?: number; max_items?: number; options?: ChoiceOption[]; fields?: Field[] }
export interface Template { /** ships with the app */ built_in?: boolean; slug: string; name: string; description: string; story: string; look: string; /** subtitle style */ captions?: string; /** a rule added on top of any style, such as SafeZone */ rules?: string; /** counted by its author */ version?: string; license?: string; kind?: string; pack?: string; own?: boolean; /** who shared it on the community site */ author?: string; en?: Pick<Template, "name" | "description">; from_video?: string; palette?: string[]; /** demo image */ pictures?: string[]; /** frames of the reference video, kept only on this machine */ ref_frames?: string[]; ref?: Reference[]; /** things the user must provide themselves */ needs?: string[]; /** typed inputs of a built-in fill-in skill */ fields?: Field[] }
export interface Reference { url: string; name: string; channel: string; story: string; duration: number; /** seconds already learned */ learned: number; aspect: string; scenes: number; /** seconds per scene, in the middle */ pace: number }
export interface TemplateJob { id: string; st: "running" | "done" | "failed"; type: "learn" | "demo" | "review"; /** text a review wrote */ result?: Record<string, string> | null; job: string; slug: string | null; error: string }
/** Where a line learned from this video goes. */
export type LearnPlace = "template" | "project" | "all" | "video"
export interface Lesson { st: "" | "running" | "ready" | "kept" | "nothing" | "failed"; lines?: { id: string; text: string; where: LearnPlace; part: "look" | "story" }[]; kept?: { template?: { slug: string; name: string; copied: boolean } } }
export interface Message { /** a preference worth keeping, and what was answered */ remember?: { t: string; st: "ask" | "done"; waiting?: string }; text: string; /** language of the chat when it was sent */ lang?: string; t: number; me?: number; ai?: number; waiting?: number; notes?: Note[]; templates?: Template[]; pictures?: AttachedPicture[]; /** old video mentioned with @ */ mentions?: { id: string; name: string }[]; /** attached documents */ files?: string[]; /** which agent is speaking */ agent?: string; /** work done before speaking */ work?: { started: number; ended: number; jobs: JobTime[] }; /** the agent stops to ask */ ask?: number; choices?: { name: string; captions: string }[] }
export type JobTime = [string, number]
/** A sentence and the sources backing it. can: the sentence states a fact so it needs a source. */
export interface Citation { sentence: string; needs: boolean; sources: { url: string; title: string; passage: string }[] }
/** Image the user puts into the video. f: path inside the video's web folder. */
export interface AttachedPicture { f: string; w: number; h: number; name: string }
export interface SceneMark { name: string; a: number; b: number }
export interface Scene extends SceneMark { picture: string }
export interface Sentence { text: string; start: number; end: number }
export interface Review { changed: number[]; outside: number[]; scenes: SceneMark[]; /** the video before the change, when its scenes are cut */ arranged?: { timeline: Timeline; scenes: Scene[]; captions?: CaptionLine[]; paths?: Paths; crossings?: Crossing[] } }
/** A sound. until means background sound spread from t to until. peak_at: the second in the file where the hit sounds, the app aligns that second to t. */
export interface SoundEffect { t: number; until?: number; name: string; about: string; volume: number; duration: number; peak_at: number }
/** One tool call from an MCP the user plugged in. */
export interface ToolCall { server: string; name: string; input: string; started: number; ended?: number; st: "running" | "done" | "failed"; result?: string }
export interface Permission { code: string; type: "voice" | "first_voice" | "tools" | "folder"; name?: string; server_name?: string; input?: string; credit?: number; answered?: boolean }
/** An item in the picture that the user adjusts by hand. p: path to the element, the rest are the changes. See crates/takeworks-page/src/edits.rs. */
/** Moved right and down, size, turned, and how much of it is seen */
export type Moved = "x" | "y" | "s" | "r" | "o"
/** Points, counted in pictures from the start of the scene */
export type MovedKeys = Partial<Record<Moved, Key[]>>
export interface ManualEdit { i: string; k: "text" | "picture" | "visuals" | "captions"; label: string; p?: (string | number)[]; g?: string; l?: string; d?: string; v?: number; n?: number; c?: number[]
  x?: number; y?: number; s?: number; r?: number; o?: number; keys?: MovedKeys; b?: number; t?: string; m?: string; f?: string; a?: "left" | "center" | "right"; u?: string; hidden?: number; /** new colours of single parts */ cs?: PartColor[]
  /** letters. `spacing` and `leading` are parts of their size, `upper: false` takes the capitals of the page away */ weight?: number; italic?: boolean; upper?: boolean; spacing?: number; leading?: number; outline?: string; outline_width?: number; /** a box behind the words */ plate?: string
  shadow?: string; /** an edge around a photo or a shape */ border?: string; border_width?: number; /** in px */ blur?: number; /** from -1 to 1 */ light?: number; contrast?: number; saturation?: number; mirror_x?: boolean; mirror_y?: boolean }
/** One of the colors a thing is made of. `k`: fill, edge or words. `at`: which parts of it have it, as places inside of it */
export interface PartColor { k: "f" | "e" | "t"; at: string[]; m: string; /** a gradient that takes this color and stays a gradient */ g?: boolean | number }
/** As the agent drew it. `mixed`: a gradient, `o` is empty then, `hue` its color all in all, and `see` says that it lets something through. */
export interface OwnColor { k: PartColor["k"]; o: string; at: string[]; mixed: number; hue?: string; see?: number }
/** The selected item, reported up by the video page. */
export interface PictureItem extends Omit<ManualEdit, "k" | "t" | "m"> { k: ManualEdit["k"] | "3d"; t?: string | null; /** how its letters are without what was changed by hand */ own?: { size: number; weight: number; italic: boolean; upper: boolean; spacing: number; leading: number }; color?: string; is_large?: boolean; /** all colors in it */ colors?: OwnColor[]; /** what everything lies on: only its color can be changed */ ground?: "scene" | "page"; /** the name the agent gave it */ called?: string; /** it is what lies at the bottom */ fills?: boolean; /** it is there in every scene */ shared?: 1; /** it covers what is under it and lets it through */ haze?: "shade" | "glow"; parent?: boolean; ng?: number[]; scene?: string; /** the picture its scene starts at, the one of the scene that is seen, how many it has, and where the thing is there by hand */ since?: number; at?: number; long?: number; pose?: Record<Moved, number> }
/** Which of the user's own files are in the video */
export interface FootageReport { used?: { name: string; folder?: string; at?: number[] }[]; unused?: { name: string; reason?: string }[]; folders?: { name: string; used: number; files: number }[] }
export interface Video { footage_report?: FootageReport | null; manual_edits?: ManualEdit[]; /** names of the documents provided */ documents?: string[]; mentions?: { id: string; name: string }[]; /** cut from the original video itself, not newly drawn */ is_cut?: boolean; /** montage cut to the beat of music from footage links */ is_beat?: boolean; /** chosen music track */ music?: { code?: string | null; drop_at?: number | null } | null; /** tools the agent has chosen: [name, where the result is saved] */ chosen_tools?: [string, StepName][] | null; /** aspect ratio, for example 16x9 */ aspect?: string; /** USD spent when using an API key */ cost?: number;
  /** the app decided no source lookup is needed */ skip_sources?: boolean; /** no voiceover */ silent?: boolean; /** built-in fill-in skill slug */ fill_in_skill?: string | null; given_script?: string; tools?: ToolCall[]; request?: Permission | null
  project?: string | null; sound_code?: string; sound_effects?: SoundEffect[]
  id: string; idea: string; idea_shown?: string; name: string; mode: string; v: number; now: number; running: boolean
  citations?: Citation[]; citing?: boolean
  voice_swapped?: boolean; previous_voice?: number; language?: string
  recorded?: boolean; first_templates?: string[]; current: StepName | null; waiting: string | null; error: string | null; needs_user?: boolean
  editing: { started: number; jobs?: [string, number][] } | null
  steps: Record<StepName, Step>; messages: Message[]; script: string[]; changed?: number[]
  sources?: { url: string; title: string }[]; doubts?: { sentence: string; reason: string }[]
  duration: number; source_duration?: number; sentences?: Sentence[]; recheck?: number[]; remaining_issues?: string[]
  /** changes nobody looked at yet could teach something */ can_learn?: boolean; /** what it follows now */ templates?: Template[]; lesson?: Lesson; /** own template that took lines from this video */ learned_template?: string
  /** made from the user's own files, without an agent */ by_hand?: boolean; timeline?: Timeline | null; captions?: CaptionLine[]; words?: WordsView; /** how the items that move do it */ paths?: Paths; crossings?: Crossing[]; captioning?: Captioning; voice_clear?: { running: boolean; ready: string[]; failed?: string[]; mostly_music?: string[] }; /** an agent drew it, and its scenes were cut by hand */ arranged?: boolean; /** why it cannot be shown on the timeline */ no_timeline?: string; /** changes that can be taken back and made again */ timeline_undo?: [number, number]
  version?: number; scenes?: Scene[] | null; locked?: SceneMark[]; review?: Review | null; undo: number
  mp4?: { version: number; mb: number; warnings?: string[] } | null
  /** where the user saved the exported video */ saved?: string
  package?: { st: "" | "running" | "done" | "failed"; version: number; jobs: string; folder?: string; scenes?: number; captions?: number; mb?: number } | null
}
export interface VideoBrief {
  by_hand?: boolean; fill_in_skill?: string | null; /** it stopped, and only the user can clear it up */ needs_user?: boolean
  aspect?: string; project?: string | null; id: string; name: string; duration: number | null; waiting: string | null; error: string | null; running: boolean
  picture: string | null; version: number; mp4: number | null; done: boolean; created?: number; current?: StepName | null; /** when the current job started */ started?: number | null
}
/** A video that just finished a run while the user was elsewhere. */
export type Outcome = "done" | "waiting" | "stuck"
/** A channel and its skill options. An empty string means let the app choose. */
/** One thing the agent always remembers. tu: the video it came from. */
export interface StyleLine { id: string; t: string; from_video?: string }
export interface SharedStyle { who: string; rules: StyleLine[] }
export interface Project { id: string; name: string; who: string; rules: StyleLine[]; /** shared lines this project does not use */ off?: string[]; template: string; music: string; eleven_voice: string; english_voice: string; voice_names: Record<string, string> }
export interface Track { code: string; name: string; duration: number; bpm: number; drop_at: number }
export type ViewMode = "chat" | "studio"
export interface MachineItem { id: string; name: string; installed: boolean; needs: string; fix: string; install?: { mb: number; measure: boolean } | null }
export type Installing = Record<string, { st: "running" | "done" | "failed" | ""; jobs: string; done: number; total: number }>
export interface EnglishVoice { id: string; name: string; about: string; preview: string; other?: boolean; /** runs on this machine, free */ machine?: boolean }
export interface Settings { agent: string; agents: { id: string; name: string; installed: boolean; signed_in: boolean; /** command that installs or signs in */ fix: string; /** never asked so far: signed_in is a guess */ unchecked?: boolean; model: string; effort: string; default_model: string }[]; checks: MachineItem[]; has_key: boolean; english_voice: string; lang: "en" | "vi"; /** USD cap per video when using an API key */ cap?: number; ready: boolean; /** new versions download by themselves */ auto_update?: boolean; /** icon in the macOS menu bar; missing when this server has none */ menu_bar?: boolean; /** opened apps are counted */ count_use?: boolean }
/** A model of the agent, effort are the thinking levels it accepts. */
export interface AgentModel { id: string; name: string; effort: string[]; /** full name when id is a general name */ real_name?: string; old?: boolean }
