// Share picture uploads between ordinary and skill-based video creation.
import { serverText } from "./format"
import { $t } from "./i18n"
import type { PendingPicture } from "./unsent"
import type { AttachedPicture } from "./types"

/** Upload each image to the video, in order. If one image is bad, stop and throw an error. */
export async function sendPictures(id: string, L: PendingPicture[]) {
  const O: AttachedPicture[] = []
  for (const x of L) {
    const r = await fetch(`/api/${id}/picture?name=${encodeURIComponent(x.file.name)}`, { method: "POST", headers: { "X-SK": "1" }, body: x.file }), j = await r.json()
    if (!r.ok) throw Error(serverText(j.error) || $t`Could not send the image`)
    O.push(j)
  }
  return O
}
