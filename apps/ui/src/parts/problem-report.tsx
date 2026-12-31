// Review the local file and the much smaller public draft independently.
import { useEffect, useState } from "react"
import { Button, buttonClass } from "@/components/ui/knowns/button"
import { Dialog } from "@/components/ui/knowns/dialog"
import { Field, Input, Textarea } from "@/components/ui/knowns/input"
import { SegmentedControl } from "@/components/ui/knowns/segmented-control"
import { $t } from "@/lib/i18n"
import { read, send } from "@/lib/store"

type Draft = { private: string; public: string; title: string }
type Summary = { private: string; public: string | null }
/** What went wrong in the chat, where no video keeps it. */
type Failed = { error: string; request: string }
type Asked = { id?: string; failed?: Failed }
const eventName = "takeworks-report"
const request = <T,>(action: string, data: object) => send<T>("problem", { action, ...data })

export function ReportButton({ id, failed }: Asked) {
  return <button type="button" className="sub sm" onClick={() => window.dispatchEvent(new CustomEvent(eventName, { detail: { id, failed } }))}>{$t`Report a problem`}</button>
}

export function ProblemReports() {
  const [active, setActive] = useState<{ id: string | null; failed?: Failed }>()
  useEffect(() => {
    const open = (e: Event) => setActive((previous) => previous ?? { id: (e as CustomEvent<Asked>).detail?.id || read().id, failed: (e as CustomEvent<Asked>).detail?.failed })
    window.addEventListener(eventName, open)
    return () => window.removeEventListener(eventName, open)
  }, [])
  return active && <ReportDialog id={active.id} failed={active.failed} close={() => setActive(undefined)} />
}

function ReportDialog({ id, failed, close }: { id: string | null; failed?: Failed; close: () => void }) {
  const [draft, setDraft] = useState<Draft>({ private: "", public: "", title: "TakeWorks" })
  const [fixedPrefix, setFixedPrefix] = useState("")
  const [busy, setBusy] = useState("collect")
  const [note, setNote] = useState("")
  const [issue, setIssue] = useState(false)
  const [url, setUrl] = useState("")
  const [summarized, setSummarized] = useState(false)
  useEffect(() => {
    let mounted = true
    request<Draft>("collect", { id, failed }).then((data) => {
      if (!mounted) return
      setDraft(data)
      setFixedPrefix(data.public.split("\n").slice(0, 3).join("\n"))
    })
      .catch((e: Error) => { if (mounted) setNote(e.message) })
      .finally(() => { if (mounted) setBusy("") })
    return () => { mounted = false }
  }, [id, failed])

  const change = (patch: Partial<Draft>) => { setUrl(""); setNote(""); setDraft({ ...draft, ...patch }) }
  const run = async (action: "summary" | "save" | "copy" | "preview") => {
    if (busy) return
    setBusy(action); setNote("")
    try {
      const text = draft.private
      if (action === "summary") {
        const { summary } = await request<{ summary: Summary | null }>("summary", { text })
        if (summary && (summary.private || summary.public)) {
          const patch: Partial<Draft> = {}
          if (summary.private) patch.private = summary.private + "\n\n" + text
          if (summary.public) patch.public = fixedPrefix ? `${fixedPrefix}\n\n${summary.public}` : summary.public
          change(patch)
          setSummarized(true)
        } else setNote($t`The agent couldn't write a summary. You can still save or copy the full report.`)
      } else if (action === "save") {
        const { saved } = await request<{ saved: boolean }>("save", { text })
        if (saved) setNote($t`Report saved`)
      } else if (action === "copy") {
        const cleaned = request<{ text: string }>("clean", { text })
        if (typeof ClipboardItem !== "undefined") {
          await navigator.clipboard.write([new ClipboardItem({ "text/plain": cleaned.then(({ text }) => new Blob([text], { type: "text/plain" })) })])
        } else await navigator.clipboard.writeText((await cleaned).text)
        setNote($t`Copied`)
      } else {
        const { url } = await request<{ url: string }>("preview", { title: draft.title, text: draft.public })
        const params = new URL(url).searchParams
        const title = params.get("title") ?? "", body = params.get("body") ?? ""
        if (body !== draft.public || title !== draft.title) setNote($t`The draft was shortened or masked. Review the text below before opening GitHub.`)
        setDraft({ ...draft, title, public: body })
        setUrl(url)
      }
    } catch (e) {
      setNote(action === "copy" ? $t`Could not copy. Select the report text and copy it manually.` : (e as Error).message)
    } finally { setBusy("") }
  }
  return <Dialog open sheet size="lg" title={$t`Report a problem`} onOpenChange={(open) => { if (!open) close() }}
    description={$t`Review and edit before sharing. Nothing is submitted automatically.`}
    footer={issue ? url
      ? <a href={url} target="_blank" rel="noreferrer" className={buttonClass("primary", "md", false, "no-underline")}>{$t`Create GitHub issue`}</a>
      : <Button disabled={!!busy || !draft.title.trim() || !draft.public.trim()} loading={busy === "preview"} onClick={() => void run("preview")}>{$t`Review public issue`}</Button>
      : <><Button variant="secondary" disabled={!!busy || !draft.private} loading={busy === "copy"} onClick={() => void run("copy")}>{$t`Copy`}</Button>
        <Button disabled={!!busy || !draft.private} loading={busy === "save"} onClick={() => void run("save")}>{$t`Save file`}</Button></>}>
    <div className="mcpForm_">
      <SegmentedControl size="sm" aria-label={$t`Report format`} value={issue ? "issue" : "full"} onValueChange={(v) => { if (!busy) { setIssue(v === "issue"); setNote("") } }}
        options={[{ value: "full", label: $t`Full report` }, { value: "issue", label: $t`Public GitHub issue` }]} />
      {busy === "collect" ? <p role="status">{$t`Collecting diagnostics…`}</p> : issue ? <>
        <p><strong>{$t`GitHub issues are public.`}</strong> {$t`Keep messages, logs, file names and video links out of this draft. GitHub opens in your browser. You decide whether to submit.`}</p>
        <Field id="issue-title" label={$t`Issue title`}><Input id="issue-title" value={draft.title} disabled={!!busy} onChange={(e) => change({ title: e.target.value })} /></Field>
        <Field id="issue-body" label={$t`Public description`}><Textarea id="issue-body" rows={7} value={draft.public} disabled={!!busy} onChange={(e) => change({ public: e.target.value })} /></Field>
      </> : <>
        <p>{$t`The full report may include private messages and logs. Send it privately only. Remove anything sensitive first.`}</p>
        <Field id="report-text" label={$t`Full report`}><Textarea id="report-text" rows={11} spellCheck={false} value={draft.private} disabled={!!busy} onChange={(e) => change({ private: e.target.value })} /></Field>
        {!summarized && <><p>{$t`Summarizing sends this text to your selected agent and uses your quota.`}</p>
          <div><Button variant="secondary" disabled={!!busy || !draft.private} loading={busy === "summary"} onClick={() => void run("summary")}>{$t`Write summary with agent`}</Button></div></>}
      </>}
      <p role="status">{note}</p>
    </div>
  </Dialog>
}
