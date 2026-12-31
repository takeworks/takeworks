// A chat can outlive its composer. Keep its job and continuation until the user returns.
import { learnFile, learnLink, learnVideo, stopLearning } from "./learn-template"
import { read, send, subscribe, loadTemplates, go } from "./store"
import { $t, translate } from "./i18n"
import { START, append, unsent, takeAttachments, takeReference, type Unsent } from "./unsent"
import { templateRx } from "./templates"
import type { Template } from "./types"
import { videoAfterLearning, type Options } from "./skill-video"

interface Choice { learn_skill: true; url?: string; video?: string; idea: string }
type Source = { file: File } | { video: string } | { url: string }

interface ChatSkill {
  text: string
  step?: string
  stop?: () => void
  resubmit?: boolean
  missing?: boolean
  error?: string
  /** The same error as the app said it, for a report */
  cause?: string
  retry?: () => void
  choose?: (from: Source) => void
  skill?: Template
}
const reading = new Set<string>()
export const isReading = (box: string) => reading.has(box)
function markReading(box: string, active: boolean) {
  if (active) reading.add(box)
  else reading.delete(box)
  listeners.forEach(f => f())
}
const chats = new Map<string, ChatSkill>()
const listeners = new Set<() => void>()
export const listen = (f: () => void) => { listeners.add(f); return () => void listeners.delete(f) }
export const chatSkill = (box: string) => chats.get(box)
function show(box: string, card?: ChatSkill) {
  if (card) chats.set(box, card)
  else chats.delete(box)
  listeners.forEach(f => f())
}
export function dismiss(box: string) { if (!chatSkill(box)?.step) show(box) }
export function insertSkill(box: string, name: string) { append(box, `#${name} `) }

function mentioned(text: string) {
  const videos = read().ds
  const tag = templateRx([], videos.map(v => v.name))?.exec(text)?.[0].slice(1)
  return videos.find(v => v.name.toLowerCase() === tag?.toLowerCase())?.id
}

// The library already polls. Follow only the job that answered this submission.
async function learn(source: Source, progress: (step: string, cancel: () => void) => void) {
  if (read().learned?.st === "running") throw Error($t`Another skill is still being made. Try again when it’s done`)
  const started = await ("file" in source ? learnFile(source.file) : "video" in source ? learnVideo(source.video) : learnLink(source.url))
  const id = started?.id
  let previous: string | undefined
  return new Promise<string>((resolve, reject) => {
    function cancel() {
      if (read().learned?.id !== id || read().learned?.st !== "running") return
      // A late completion must never start a video after Stop.
      stop()
      stopLearning()
      reject(Error($t`Learning stopped`))
    }
    function check() {
      const job = read().learned
      if (job && job.id === id && job.type === "learn") {
        if (job.st === "running") {
          if (previous !== job.job) progress(translate(job.job) || $t`Learning a skill`, cancel)
          previous = job.job
          return
        }
        stop()
        if (job.st === "done" && job.slug) return resolve(job.slug)
        if (job.error) return reject(Error(translate(job.error), { cause: job.error }))
      }
      stop()
      reject(Error($t`Learning stopped`))
    }
    const stop = subscribe(check)
    check()
  })
}

function start(box: string, text: string, idea: string, options: Options, sent: Unsent, source?: Source) {
  const footage = (sent.clips ?? []).filter(f => !(source && "file" in source && source.file === f))
  const create = idea ? videoAfterLearning(idea, options, sent, footage) : null
  if (create) takeAttachments(box, sent)
  else if (source && "file" in source) takeReference(box, source.file)
  const display = (state: Omit<ChatSkill, "text">) => show(box, { text, ...state })
  const run = async (from: Source, savedSlug?: string) => {
    if (chatSkill(box)?.step) return
    display({ step: $t`Learning a skill` })
    let slug = savedSlug, skill: Template | undefined
    try {
      slug ??= await learn(from, (step, stop) => display({ step, stop }))
      await loadTemplates()
      skill = read().templates.find(m => m.slug === slug)
      if (!skill) throw Error($t`Something went wrong with this skill. Try again`)
      if (create) {
        display({ skill, step: $t`Making your video` })
        const id = await create(skill.name)
        if (box === START ? read().page === "start" && !read().id : read().id === box) go("v/" + id)
      }
      display({ skill })
    } catch (e) {
      display({ skill, error: (e as Error).message, cause: String((e as Error).cause ?? (e as Error).message), retry: () => void run(from, slug) })
    }
  }
  if (source) void run(source)
  else display({ missing: true, choose: from => void run(from) })
}

/** True consumes the submission. A blocked send keeps the draft intact for retry. */
export async function routeSkill(box: string, text: string, clips: File[], options: Options) {
  if (isReading(box)) return "blocked"
  const pending = chatSkill(box)
  const file = clips[0], video = text.includes("@") ? mentioned(text) : undefined
  if (pending?.choose && ((!text && file) || (video && text.startsWith("@")) || /^https?:\/\/\S+$/i.test(text))) {
    if (file) takeReference(box, file)
    pending.choose(file ? { file } : video ? { video } : { url: text })
    return true
  }
  if (!text) return false
  const sent = { ...unsent(box), clips }
  markReading(box, true)
  let choice: Choice | { error: string } | null
  try {
    choice = await send<Choice | { error: string } | null>("chat-output", { text, open: box === START ? "" : box })
  } catch (e) {
    choice = { error: (e as Error).message || $t`Something went wrong` }
  } finally {
    markReading(box, false)
  }
  if (choice && "error" in choice) {
    if (chatSkill(box)?.step) throw Error(choice.error)
    show(box, { text, error: translate(choice.error), cause: choice.error, resubmit: true })
    return "blocked"
  }
  if (!choice?.learn_skill) {
    if ((pending?.missing || pending?.resubmit) && chatSkill(box) === pending) dismiss(box)
    return false
  }
  if (chatSkill(box)?.step) throw Error($t`Another skill is still being made. Try again when it’s done`)
  const id = video || choice.video
  const source = id ? { video: id } : choice.url ? { url: choice.url } : file ? { file } : undefined
  start(box, text, choice.idea, options, sent, source)
  return true
}
