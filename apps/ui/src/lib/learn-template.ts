// Template jobs running in the background: learning from a reference video, drawing demo images. Tracked here so the user is still notified when they finish, even if they went elsewhere.
import { notify, patch, read, send, loadTemplates } from "./store"
import type { TemplateJob } from "./types"
import { translate, $t } from "./i18n"
import { serverText } from "./format"

let timer = 0
function accept(L: TemplateJob[]) {
  const old = read().learned, fresh = L.find((j) => j.type !== "review") ?? null  // a review belongs to the box that asked for it
  if (JSON.stringify(old) !== JSON.stringify(fresh)) patch({ learned: fresh })
  clearTimeout(timer)
  if (fresh?.st === "running") timer = window.setTimeout(() => void viewLearning(), 900)
  else if (old?.st === "running" && fresh?.st === "done") void loadTemplates().then(() => { const m = read().templates.find((x) => x.slug === fresh.slug); if (m) notify(fresh.type === "demo" ? $t`Demo frames are ready for #${m.name}` : $t`Skill #${m.name} is ready`) })
  else if (old?.st === "running" && fresh?.st === "failed" && read().page !== "store") notify(translate(fresh.error))
  return fresh
}
export const viewLearning = () => send<TemplateJob[]>("template-jobs").then(accept, () => { if (read().learned?.st === "running") timer = window.setTimeout(() => void viewLearning(), 2500) })
export const learnLink = (url: string) => send<TemplateJob[]>("template-jobs", { url }).then(accept)
export const learnVideo = (video: string) => send<TemplateJob[]>("template-jobs", { video }).then(accept)
export const drawDemo = (demo: string) => send<TemplateJob[]>("template-jobs", { demo }).then(accept)
/** Stop the running job, or dismiss the error message. */
export const stopLearning = () => {
  const h = read().learned
  if (h) void send<TemplateJob[]>("template-jobs", { stop: h.id }).then(() => {
    if (read().learned?.id === h.id) { clearTimeout(timer); patch({ learned: null }) }
  }, (e: Error) => notify(e.message))
}
export async function learnFile(f: File) {
  const r = await fetch(`/api/template-file?name=${encodeURIComponent(f.name)}`, { method: "POST", headers: { "X-SK": "1" }, body: f }), j = await r.json()
  if (!r.ok) throw Error(serverText(j.error) || $t`Something went wrong`)
  return accept(j as TemplateJob[])
}
