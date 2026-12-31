// Resume a combined request after learning. Keep a paused video across upload retries.
import { addClips } from "./footage"
import { sendPictures } from "./send-pictures"
import { send } from "./store"
import { $t } from "./i18n"
import type { Video } from "./types"
import type { Unsent } from "./unsent"

export type Options = { project?: string | null; aspect?: string; default_aspect?: string; skip_style?: boolean }

export function videoAfterLearning(idea: string, options: Options, sent: Unsent, footage: File[]) {
  const pictures = [...sent.pictures], clips = [...footage]
  // The drawing step discovers video-scoped footage by its @mention in the brief.
  const mentions = clips.map(f => " @" + f.name).join("")
  const paused = pictures.length > 0 || clips.length > 0
  let video: Video | undefined
  return async (name: string) => {
    video ??= await send<Video>("create", {
      ...options, mode: "together", idea: `#${name} ${idea}${mentions}`,
      ...(sent.files.length ? { documents: sent.files.map(({ name, wording }) => ({ name, wording })) } : {}),
      ...(sent.music ? { music_code: sent.music.code } : {}),
      ...(paused ? { running: false } : {}),
    })
    while (pictures.length) {
      await sendPictures(video.id, [pictures[0]])
      pictures.shift()
    }
    while (clips.length) {
      const added = await addClips([clips[0]], "video:" + video.id)
      if (!added.length) throw Error($t`Could not send the file`)
      clips.shift()
    }
    if (paused) await send(video.id + "/next", {})
    return video.id
  }
}
