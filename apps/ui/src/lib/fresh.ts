// When the interface files change under an open window, load the new ones the next time the window comes back to the front.
// It never reloads over something the user is writing, playing, setting up or editing in Studio.
const tag = () => fetch("/dist/app.js", { method: "HEAD", cache: "no-store" }).then((r) => (r.ok ? r.headers.get("etag") : null), () => null)

const busy = () =>
  document.body.classList.contains("studio") ||
  !!document.querySelector(".welcome, dialog[open], [role=dialog], [role=menu]") ||
  [...document.querySelectorAll<HTMLElement>("textarea, input:not([type=checkbox]):not([type=radio]):not([type=range]), [contenteditable=true]")].some((e) => ("value" in e ? String(e.value) : e.textContent ?? "").trim()) ||
  [...document.querySelectorAll<HTMLMediaElement>("audio, video")].some((m) => !m.paused && !m.muted)

export async function keepFresh() {
  const loaded = await tag()
  if (!loaded) return
  addEventListener("focus", async () => {
    const now = await tag()
    if (now && now !== loaded && !busy()) location.reload()
  })
}
