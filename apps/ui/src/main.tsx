import { ProblemReports } from "@/parts/problem-report"
import { keepFresh } from "@/lib/fresh"
import "./styles/base.css"
import "./styles/knowns.css"
import "./styles/workspace.css"
import "./styles/templates.css"
import "./styles/conversation.css"
import "./styles/settings.css"
import "./styles/setup.css"
import "./styles/welcome.css"
import "./styles/panels.css"
import "./styles/range.css"
import "./styles/project.css"
import "./styles/working.css"
import "./styles/tool-calls.css"
import "./styles/quota.css"
import "./styles/mcp.css"
import "./styles/editing.css"
import "./styles/style.css"
import "./styles/footage.css"
import "./styles/by-hand.css"
import "./styles/fill-in.css"
import "./styles/preview.css"
import { useEffect, useRef } from "react"
import { createRoot } from "react-dom/client"
import { animate } from "@/lib/motion"
import { startTooltips } from "@/lib/tooltips"
import { startPanels } from "@/lib/panels"
import { watchUse } from "@/lib/in-use"
import { begin, hasChat, patch, read, useStore, view } from "@/lib/store"
import { SettingsScreen } from "@/screens/settings"
import { WelcomeScreen } from "@/screens/welcome"
import { TemplateLibrary } from "@/screens/template-library"
import { VideoScreen } from "@/screens/video"
import { StartPage } from "@/screens/start"
import { Notice } from "@/parts/common"
import { Sidebar, TopBar, useBodyClass } from "@/parts/shell"
import { Library } from "@/screens/library"
import { FootageScreen } from "@/screens/footage"
import { UpdateWindow } from "@/screens/update-window"
import { ResizeHandle } from "@/parts/resize-handle"
import { $t } from "@/lib/i18n"

function App() {
  const id = useStore((s) => s.id), openProject = useStore((s) => s.openProject), installed = useStore((s) => !!s.p), page = useStore((s) => s.page), screen = useRef<HTMLElement>(null), head = useRef(true)
  useBodyClass()
  useEffect(() => { if (!head.current) animate(screen.current?.firstElementChild, [{ opacity: 0 }, { opacity: 1 }]); if (!id || installed) head.current = false }, [id, installed, page, openProject])
  if (!id && page === "welcome") return <><WelcomeScreen /><Notice /></>
  return <>
    <Sidebar />
    <ResizeHandle k="sidebar" name={$t`Resize sidebar`} board="side" />
    <div id="app"><TopBar /><main id="main" ref={screen}>{!id ? (page === "store" ? <TemplateLibrary /> : page === "footage" ? <FootageScreen /> : page === "settings" ? <SettingsScreen /> :  page === "library" ? <Library key={openProject} /> : <StartPage />) : installed && <VideoScreen key={id} />}</main></div>
    <Notice />
  </>
}

// Tab switches between Chat and Studio. For someone navigating by keyboard (just pressed Shift+Tab), give Tab back to them
let byKeyboard = false
addEventListener("pointerdown", () => { byKeyboard = false }, true)
addEventListener("keydown", (e) => {
  if (e.key === "Escape") patch({ drawer: false })
  if (e.key !== "Tab" || document.querySelector("dialog[open]")) return
  if (e.shiftKey) { byKeyboard = true; return }
  if (byKeyboard || !read().p || !hasChat(read()) || e.ctrlKey || e.metaKey || e.altKey || (e.target as Element).closest("input,[contenteditable]")) return
  e.preventDefault()
  if (!e.repeat) view(read().view === "chat" ? "studio" : "chat")
})
addEventListener("click", (e) => { if (read().drawer && !(e.target as Element).closest("#side,#sidebar")) patch({ drawer: false }) })
// an app has no menu of the browser, except where there is text to copy or to write
addEventListener("contextmenu", (e) => { if (!(e.target as Element).closest("input,textarea,[contenteditable],pre,code,.flow,.err") && !getSelection()?.toString()) e.preventDefault() })
// a file dropped in the wrong place is ignored, so the browser does not open it
addEventListener("dragover", (e) => { if (e.dataTransfer?.types.includes("Files")) { e.preventDefault(); e.dataTransfer.dropEffect = read().id && !document.querySelector(".he") ? "none" : "copy" } })
addEventListener("drop", (e) => { if (e.dataTransfer?.types.includes("Files")) e.preventDefault() })

const root = createRoot(document.getElementById("root")!)
if (new URLSearchParams(location.search).has("update-window")) root.render(<UpdateWindow />)
else {
  startTooltips()
  begin()
  startPanels()
  root.render(<><App /><ProblemReports /></>)
  void keepFresh()
  watchUse()
}
