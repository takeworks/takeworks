// Generic form rendered from a built-in fill-in skill's fields.json.
// Works with no agent installed, and re-opens inside the video workspace to tweak inputs and rebuild.
import { useEffect, useMemo, useRef, useState, type FormEvent, type ReactNode } from "react"
import { createPortal } from "react-dom"
import { Button } from "@/components/ui/knowns/button"
import { Input } from "@/components/ui/knowns/input"
import { SegmentedControl } from "@/components/ui/knowns/segmented-control"
import { Spinner } from "@/components/ui/knowns/spinner"
import { ACCEPT, addClips, levels, linkFolders, loadClips, visible, visibleFolders, type Clip, type LinkedFolder } from "@/lib/footage"
import { $t, EN } from "@/lib/i18n"
import { mmss } from "@/lib/format"
import { call, carry, go, loadTemplates, notify, send, useStore, work } from "@/lib/store"
import type { ChoiceOption, Field, Template, Track, Video } from "@/lib/types"
import { JobList } from "./agent-reply"
import { Icon } from "./icon"
import { ResultCard } from "./result-card"
import { Stuck } from "./stuck"
import { useBox } from "./use-box"

type Values = Record<string, unknown>

const fieldLabel = (f: Field) => (EN ? f.label : f.label_vi || f.label)
const optionLabel = (o: ChoiceOption) => (EN ? o.label : o.label_vi || o.label)

function defaultValues(fields: Field[], initial?: Values): Values {
  const out: Values = { ...(initial ?? {}) }
  for (const f of fields) {
    if (out[f.key] === undefined && f.default !== undefined) out[f.key] = f.default
  }
  return out
}

function accepts(f: Field, kind: Clip["kind"]) {
  return !f.accept?.length || f.accept.includes(kind)
}

function FilesField({
  field,
  value,
  onChange,
  clips,
  folders,
  scope,
  disabled,
}: {
  field: Field
  value: unknown
  onChange: (v: unknown) => void
  clips: Clip[]
  folders: LinkedFolder[]
  scope: string
  disabled?: boolean
}) {
  const obj = value && typeof value === "object" && !Array.isArray(value) ? (value as { folder?: string; files?: string[] }) : null
  const list = Array.isArray(value) ? (value as string[]) : obj?.files ?? []
  const folderId = obj?.folder ?? ""
  const [mode, setMode] = useState<"folder" | "files">(folderId || (!list.length && folders.length > 0) ? "folder" : "files")
  const [uploading, setUploading] = useState(false)
  const fileInput = useRef<HTMLInputElement>(null)
  const linking = useStore((s) => s.linking)

  const usableClips = useMemo(() => clips.filter((c) => accepts(field, c.kind)), [clips, field])
  const selectedFolder = folders.find((f) => f.id === folderId || f.name === folderId)

  const toggleFile = (id: string) => {
    const next = list.includes(id) ? list.filter((x) => x !== id) : [...list, id]
    onChange(next)
  }

  const pickMode = (next: string) => {
    const m = next as "folder" | "files"
    setMode(m)
    if (m === "folder") onChange(folderId ? { folder: folderId } : folders[0] ? { folder: folders[0].id } : {})
    else onChange(list)
  }

  const upload = async (files: FileList | null) => {
    if (!files?.length || uploading) return
    setUploading(true)
    try {
      const added = await addClips([...files], scope)
      const ids = added.filter((c) => accepts(field, c.kind)).map((c) => c.id)
      if (ids.length) {
        setMode("files")
        onChange([...new Set([...list, ...ids])])
      }
    } finally {
      setUploading(false)
    }
  }

  const minCount = field.min_items ?? 1
  const chosenCount = mode === "folder" ? (selectedFolder?.files ?? 0) : list.length

  return (
    <div className="fi-files">
      <div className="fi-files-head">
        <SegmentedControl
          size="sm"
          aria-label={fieldLabel(field)}
          value={mode}
          onValueChange={pickMode}
          options={[
            { value: "folder", label: $t`Folder` },
            { value: "files", label: $t`Files` },
          ]}
        />
        <span className="fi-count">
          {chosenCount > 0 ? $t`${chosenCount} file(s)` : $t`At least ${minCount} files`}
        </span>
      </div>

      {mode === "folder" ? (
        <div className="fi-folder-row">
          {folders.length > 0 ? (
            <div className="fi-folder-list" role="radiogroup" aria-label={$t`Linked folders`}>
              {folders.map((f) => {
                const active = selectedFolder?.id === f.id
                return (
                  <button
                    type="button"
                    key={f.id}
                    role="radio"
                    aria-checked={active}
                    className={`fi-chip${active ? " on" : ""}`}
                    disabled={disabled || f.state !== "ready"}
                    onClick={() => onChange({ folder: f.id })}
                  >
                    <Icon n="open" />
                    <span>{f.name}</span>
                    <small>{f.state === "ready" ? $t`${f.files} file(s)` : $t`Not found`}</small>
                  </button>
                )
              })}
            </div>
          ) : (
            <p className="fi-empty">{$t`No linked folder yet. Link a folder or switch to Files.`}</p>
          )}
          <Button
            type="button"
            variant="secondary"
            size="sm"
            loading={linking}
            disabled={disabled}
            icon={<Icon n="open" />}
            onClick={() => void linkFolders(scope)}
          >
            {$t`Link folder`}
          </Button>
        </div>
      ) : (
        <div className="fi-grid-wrap">
          {usableClips.length > 0 ? (
            <div className="fi-grid" role="group" aria-label={fieldLabel(field)}>
              {usableClips.slice(0, 60).map((c) => {
                const on = list.includes(c.id)
                return (
                  <button
                    type="button"
                    key={c.id}
                    className={`fi-thumb${on ? " on" : ""}`}
                    aria-pressed={on}
                    disabled={disabled}
                    onClick={() => toggleFile(c.id)}
                    title={c.name}
                  >
                    <img src={`/footage/${c.id}/thumb`} alt="" loading="lazy" />
                    <span className="fi-thumb-name">{c.name}</span>
                    {on && <span className="fi-check" aria-hidden="true"><Icon n="tick" /></span>}
                  </button>
                )
              })}
            </div>
          ) : (
            <p className="fi-empty">{$t`No photos or clips in your library yet.`}</p>
          )}
          <div className="fi-actions">
            <Button
              type="button"
              variant="secondary"
              size="sm"
              loading={uploading}
              disabled={disabled}
              icon={<Icon n="plus" />}
              onClick={() => fileInput.current?.click()}
            >
              {$t`Add files`}
            </Button>
            {list.length > 0 && (
              <button type="button" className="gh sm" disabled={disabled} onClick={() => onChange([])}>
                {$t`Clear selection`}
              </button>
            )}
          </div>
          <input
            ref={fileInput}
            type="file"
            multiple
            accept="image/*,video/*,.heic,.mkv,.webm"
            hidden
            onChange={(e) => { void upload(e.target.files); e.target.value = "" }}
          />
        </div>
      )}
    </div>
  )
}

function SingleFileField({
  field,
  value,
  onChange,
  clips,
  tracks,
  scope,
  disabled,
}: {
  field: Field
  value: unknown
  onChange: (v: unknown) => void
  clips: Clip[]
  tracks: Track[]
  scope: string
  disabled?: boolean
}) {
  const isAudio = field.accept?.length === 1 && field.accept[0] === "audio"
  const [uploading, setUploading] = useState(false)
  const fileInput = useRef<HTMLInputElement>(null)

  if (isAudio) {
    const selected = typeof value === "string" ? value : ""
    return (
      <select
        className="fi-select"
        aria-label={fieldLabel(field)}
        value={selected}
        disabled={disabled}
        onChange={(e) => onChange(e.target.value || undefined)}
      >
        <option value="">{$t`Composed music (automatic)`}</option>
        {tracks.map((t) => (
          <option key={t.code} value={t.code}>
            {t.name} ({mmss(t.duration)})
          </option>
        ))}
      </select>
    )
  }

  const obj = value && typeof value === "object" ? (value as { id?: string; from?: number; to?: number }) : null
  const id = typeof value === "string" ? value : obj?.id ?? ""
  const from = obj?.from
  const to = obj?.to
  const usable = useMemo(() => clips.filter((c) => accepts(field, c.kind)), [clips, field])
  const chosen = usable.find((c) => c.id === id)

  const setId = (nextId: string) => {
    if (!nextId) onChange(undefined)
    else onChange({ id: nextId })
  }
  const setTrim = (part: "from" | "to", raw: string) => {
    if (!id) return
    const next: { id: string; from?: number; to?: number } = { id, ...(from !== undefined ? { from } : {}), ...(to !== undefined ? { to } : {}) }
    if (raw.trim() === "") delete next[part]
    else {
      const n = Number(raw)
      if (Number.isFinite(n) && n >= 0) next[part] = n
    }
    onChange(next)
  }

  const upload = async (files: FileList | null) => {
    if (!files?.length || uploading) return
    setUploading(true)
    try {
      const added = await addClips([files[0]!], scope)
      if (added[0] && accepts(field, added[0].kind)) setId(added[0].id)
    } finally {
      setUploading(false)
    }
  }

  return (
    <div className="fi-single">
      <div className="fi-single-row">
        <select
          className="fi-select"
          aria-label={fieldLabel(field)}
          value={id}
          disabled={disabled}
          onChange={(e) => setId(e.target.value)}
        >
          <option value="">{$t`None (wall without cut-out)`}</option>
          {usable.map((c) => (
            <option key={c.id} value={c.id}>
              {c.name}{c.seconds ? ` (${mmss(c.seconds)})` : ""}
            </option>
          ))}
        </select>
        <Button
          type="button"
          variant="secondary"
          size="md"
          loading={uploading}
          disabled={disabled}
          icon={<Icon n="plus" />}
          onClick={() => fileInput.current?.click()}
        >
          {$t`Upload`}
        </Button>
        <input
          ref={fileInput}
          type="file"
          accept={ACCEPT}
          hidden
          onChange={(e) => { void upload(e.target.files); e.target.value = "" }}
        />
      </div>
      {chosen && chosen.kind === "video" && (
        <div className="fi-trim">
          <label>
            <span>{$t`Start (s)`}</span>
            <Input
              type="number"
              min={0}
              max={chosen.seconds ?? undefined}
              step={0.5}
              value={from ?? ""}
              placeholder="0"
              disabled={disabled}
              onChange={(e) => setTrim("from", e.target.value)}
            />
          </label>
          <label>
            <span>{$t`End (s)`}</span>
            <Input
              type="number"
              min={0}
              max={chosen.seconds ?? undefined}
              step={0.5}
              value={to ?? ""}
              placeholder={chosen.seconds ? String(Math.round(chosen.seconds)) : ""}
              disabled={disabled}
              onChange={(e) => setTrim("to", e.target.value)}
            />
          </label>
        </div>
      )}
    </div>
  )
}

function GroupFilesField({
  field,
  value,
  onChange,
  clips,
  folderId,
  usedElsewhere,
  chapterNames,
  chapterIndex,
  onMoveToChapter,
  disabled,
}: {
  field: Field
  value: unknown
  onChange: (v: string[]) => void
  clips: Clip[]
  folderId: string
  usedElsewhere: Set<string>
  chapterNames: string[]
  chapterIndex: number
  onMoveToChapter?: (fileId: string, targetChapter: number) => void
  disabled?: boolean
}) {
  const list = Array.isArray(value)
    ? value.map((x) => (typeof x === "string" ? x : (x as { id?: string })?.id ?? "")).filter(Boolean)
    : []
  const [picking, setPicking] = useState<{ mode: "add" | "swap"; index: number } | null>(null)
  const maxItems = field.max_items ?? 4
  const minItems = field.min_items ?? 1

  const clipMap = useMemo(() => new Map(clips.map((c) => [c.id, c])), [clips])
  const pool = useMemo(() => {
    const usable = clips.filter((c) => accepts(field, c.kind))
    if (!folderId) return usable
    const inFolder = usable.filter((c) => c.folder === folderId)
    return inFolder.length > 0 ? inFolder : usable
  }, [clips, field, folderId])

  const move = (idx: number, delta: number) => {
    const target = idx + delta
    if (target < 0 || target >= list.length) return
    const next = [...list]
    const tmp = next[idx]!
    next[idx] = next[target]!
    next[target] = tmp
    onChange(next)
  }

  const remove = (idx: number) => {
    onChange(list.filter((_, i) => i !== idx))
  }

  const choose = (id: string) => {
    if (!picking) return
    if (picking.mode === "swap") {
      onChange(list.map((cur, i) => (i === picking.index ? id : cur)))
    } else if (!list.includes(id) && list.length < maxItems) {
      onChange([...list, id])
    }
    setPicking(null)
  }

  return (
    <div className="fi-ch-files">
      <div className="fi-ch-strip" role="list" aria-label={fieldLabel(field)}>
        {list.map((id, idx) => {
          const clip = clipMap.get(id)
          const activeSwap = picking?.mode === "swap" && picking.index === idx
          return (
            <div key={`${id}-${idx}`} role="listitem" className={`fi-pic${activeSwap ? " on" : ""}`}>
              <div className="fi-pic-frame">
                <img src={`/footage/${id}/thumb`} alt={clip?.name ?? id} loading="lazy" />
                {clip?.kind === "video" && <span className="fi-pic-tag">{$t`Clip`}</span>}
                <button
                  type="button"
                  className="fi-pic-del"
                  aria-label={$t`Remove`}
                  title={$t`Leave out`}
                  disabled={disabled || list.length <= minItems}
                  onClick={() => remove(idx)}
                >
                  <Icon n="x" />
                </button>
              </div>
              <span className="fi-pic-name" title={clip?.name ?? id}>{clip?.name ?? id}</span>
              <div className="fi-pic-bar">
                <button
                  type="button"
                  className="fi-mini"
                  aria-label={$t`Move earlier`}
                  title={$t`Move earlier`}
                  disabled={disabled || idx === 0}
                  onClick={() => move(idx, -1)}
                >
                  ←
                </button>
                <button
                  type="button"
                  className="fi-mini"
                  aria-label={$t`Move later`}
                  title={$t`Move later`}
                  disabled={disabled || idx === list.length - 1}
                  onClick={() => move(idx, 1)}
                >
                  →
                </button>
                <button
                  type="button"
                  className="fi-mini"
                  aria-pressed={activeSwap}
                  disabled={disabled}
                  onClick={() => setPicking(activeSwap ? null : { mode: "swap", index: idx })}
                >
                  {$t`Swap`}
                </button>
              </div>
              {onMoveToChapter && chapterNames.length > 1 && list.length > minItems && (
                <select
                  className="fi-move-ch"
                  aria-label={$t`Move to another chapter`}
                  value=""
                  disabled={disabled}
                  onChange={(e) => {
                    const target = Number(e.target.value)
                    if (Number.isInteger(target) && target !== chapterIndex) onMoveToChapter(id, target)
                  }}
                >
                  <option value="">{$t`Move to…`}</option>
                  {chapterNames.map((name, ci) =>
                    ci !== chapterIndex ? (
                      <option key={ci} value={ci}>
                        #{ci + 1} {name || $t`Chapter`}
                      </option>
                    ) : null,
                  )}
                </select>
              )}
            </div>
          )
        })}
        {list.length < maxItems && (
          <button
            type="button"
            className="fi-pic-add"
            disabled={disabled}
            onClick={() => setPicking(picking?.mode === "add" ? null : { mode: "add", index: -1 })}
          >
            <Icon n="plus" />
            <span>{$t`Add`}</span>
          </button>
        )}
      </div>

      {picking && (
        <div className="fi-picker">
          <div className="fi-picker-head">
            <span>{picking.mode === "swap" ? $t`Pick a replacement` : $t`Add photo or clip`}</span>
            <button type="button" className="gh sm" onClick={() => setPicking(null)}>{$t`Close`}</button>
          </div>
          {pool.length > 0 ? (
            <div className="fi-grid">
              {pool.slice(0, 60).map((c) => {
                const inThis = list.includes(c.id)
                const usedOther = usedElsewhere.has(c.id)
                return (
                  <button
                    type="button"
                    key={c.id}
                    className={`fi-thumb${inThis ? " on" : ""}${usedOther ? " used" : ""}`}
                    disabled={disabled || inThis || usedOther}
                    onClick={() => choose(c.id)}
                    title={usedOther ? $t`Already used in another chapter` : c.name}
                  >
                    <img src={`/footage/${c.id}/thumb`} alt="" loading="lazy" />
                    <span className="fi-thumb-name">{c.name}</span>
                  </button>
                )
              })}
            </div>
          ) : (
            <p className="fi-empty">{$t`No photos or clips available.`}</p>
          )}
        </div>
      )}
    </div>
  )
}

function FieldInput({
  field,
  value,
  onChange,
  clips,
  folders,
  tracks,
  scope,
  disabled,
  folderId,
}: {
  field: Field
  value: unknown
  onChange: (v: unknown) => void
  clips: Clip[]
  folders: LinkedFolder[]
  tracks: Track[]
  scope: string
  disabled?: boolean
  folderId?: string
}) {
  if (field.type === "text") {
    return (
      <Input
        type="text"
        value={typeof value === "string" ? value : ""}
        maxLength={field.max}
        placeholder={typeof field.default === "string" ? field.default : ""}
        disabled={disabled}
        onChange={(e) => onChange(e.target.value)}
      />
    )
  }
  if (field.type === "number" || field.type === "seconds") {
    return (
      <div className="fi-num">
        <Input
          type="number"
          min={field.min}
          max={field.max}
          step={field.type === "seconds" ? 1 : "any"}
          value={typeof value === "number" || typeof value === "string" ? String(value) : ""}
          disabled={disabled}
          onChange={(e) => onChange(e.target.value === "" ? "" : Number(e.target.value))}
        />
        {field.min !== undefined && field.max !== undefined && (
          <small className="fi-hint">{field.min}–{field.max}{field.type === "seconds" ? " s" : ""}</small>
        )}
      </div>
    )
  }
  if (field.type === "choice") {
    const opts = field.options ?? []
    const current = typeof value === "string" ? value : (typeof field.default === "string" ? field.default : opts[0]?.value ?? "")
    if (opts.length <= 4) {
      return (
        <SegmentedControl
          size="md"
          aria-label={fieldLabel(field)}
          value={current}
          onValueChange={(v) => onChange(v)}
          options={opts.map((o) => ({ value: o.value, label: optionLabel(o) }))}
        />
      )
    }
    return (
      <select className="fi-select" aria-label={fieldLabel(field)} value={current} disabled={disabled} onChange={(e) => onChange(e.target.value)}>
        {opts.map((o) => <option key={o.value} value={o.value}>{optionLabel(o)}</option>)}
      </select>
    )
  }
  if (field.type === "colour") {
    const hex = typeof value === "string" ? value : (typeof field.default === "string" ? field.default : "#111111")
    return (
      <div className="fi-colour">
        <input type="color" value={/^#[0-9a-fA-F]{6}$/.test(hex) ? hex : "#111111"} disabled={disabled} onChange={(e) => onChange(e.target.value.toUpperCase())} />
        <Input type="text" value={hex} maxLength={7} disabled={disabled} onChange={(e) => onChange(e.target.value)} />
      </div>
    )
  }
  if (field.type === "file") {
    return <SingleFileField field={field} value={value} onChange={onChange} clips={clips} tracks={tracks} scope={scope} disabled={disabled} />
  }
  if (field.type === "files") {
    return <FilesField field={field} value={value} onChange={onChange} clips={clips} folders={folders} scope={scope} disabled={disabled} />
  }
  if (field.type === "groups") {
    const rows = Array.isArray(value) ? (value as Values[]) : []
    const sub = field.fields ?? []
    const minGroups = field.min_items ?? 0
    const maxGroups = field.max_items ?? 12
    const filesKey = sub.find((sf) => sf.type === "files")?.key ?? ""
    const headingKey = sub.find((sf) => sf.type === "text")?.key ?? ""
    const chapterNames = rows.map((r) => (typeof r[headingKey] === "string" ? (r[headingKey] as string) : ""))

    const moveRow = (idx: number, delta: number) => {
      const target = idx + delta
      if (target < 0 || target >= rows.length) return
      const next = [...rows]
      const tmp = next[idx]!
      next[idx] = next[target]!
      next[target] = tmp
      onChange(next)
    }

    const moveFileBetween = (fromIdx: number, fileId: string, toIdx: number) => {
      if (!filesKey || fromIdx === toIdx) return
      const filesField = sub.find((sf) => sf.key === filesKey)
      const maxFiles = filesField?.max_items ?? 4
      const targetList = Array.isArray(rows[toIdx]?.[filesKey]) ? (rows[toIdx]![filesKey] as string[]) : []
      if (targetList.length >= maxFiles || targetList.includes(fileId)) {
        notify($t`That chapter already has the maximum number of pictures`)
        return
      }
      const next = rows.map((r, i) => {
        if (i === fromIdx) {
          const cur = Array.isArray(r[filesKey]) ? (r[filesKey] as string[]) : []
          return { ...r, [filesKey]: cur.filter((x) => x !== fileId) }
        }
        if (i === toIdx) {
          return { ...r, [filesKey]: [...targetList, fileId] }
        }
        return r
      })
      onChange(next)
    }

    return (
      <div className="fi-groups">
        {rows.length === 0 && !field.required && (
          <p className="fi-empty">
            {$t`Built automatically from your photo dates when you make the video. You can rename or swap pictures after, or add chapters now.`}
          </p>
        )}
        {rows.map((row, idx) => {
          const usedElsewhere = new Set<string>()
          if (filesKey) {
            rows.forEach((other, oi) => {
              if (oi === idx) return
              const arr = Array.isArray(other[filesKey]) ? other[filesKey] : []
              for (const x of arr) {
                const id = typeof x === "string" ? x : (x as { id?: string })?.id
                if (id) usedElsewhere.add(id)
              }
            })
          }
          return (
            <div key={idx} className="fi-group-card">
              <div className="fi-group-head">
                <b>#{idx + 1}</b>
                <div className="fi-group-acts">
                  <button
                    type="button"
                    className="fi-mini"
                    aria-label={$t`Move up`}
                    title={$t`Move up`}
                    disabled={disabled || idx === 0}
                    onClick={() => moveRow(idx, -1)}
                  >
                    ↑
                  </button>
                  <button
                    type="button"
                    className="fi-mini"
                    aria-label={$t`Move down`}
                    title={$t`Move down`}
                    disabled={disabled || idx === rows.length - 1}
                    onClick={() => moveRow(idx, 1)}
                  >
                    ↓
                  </button>
                  <button
                    type="button"
                    className="gh sm"
                    disabled={disabled || (rows.length <= minGroups && minGroups > 0)}
                    onClick={() => onChange(rows.filter((_, i) => i !== idx))}
                  >
                    {$t`Remove`}
                  </button>
                </div>
              </div>
              {sub.map((sf) => (
                <div key={sf.key} className="fi-field">
                  <label className="fi-sublabel">{fieldLabel(sf)}</label>
                  {sf.type === "files" ? (
                    <GroupFilesField
                      field={sf}
                      value={row[sf.key]}
                      onChange={(v) => onChange(rows.map((r, i) => (i === idx ? { ...r, [sf.key]: v } : r)))}
                      clips={clips}
                      folderId={folderId ?? ""}
                      usedElsewhere={usedElsewhere}
                      chapterNames={chapterNames}
                      chapterIndex={idx}
                      onMoveToChapter={(fid, toIdx) => moveFileBetween(idx, fid, toIdx)}
                      disabled={disabled}
                    />
                  ) : (
                    <FieldInput
                      field={sf}
                      value={row[sf.key]}
                      onChange={(v) => onChange(rows.map((r, i) => (i === idx ? { ...r, [sf.key]: v } : r)))}
                      clips={clips}
                      folders={folders}
                      tracks={tracks}
                      scope={scope}
                      disabled={disabled}
                      folderId={folderId}
                    />
                  )}
                </div>
              ))}
            </div>
          )
        })}
        {rows.length < maxGroups && (
          <Button
            type="button"
            variant="secondary"
            size="sm"
            disabled={disabled}
            icon={<Icon n="plus" />}
            onClick={() => onChange([...rows, defaultValues(sub)])}
          >
            {$t`Add chapter`}
          </Button>
        )}
      </div>
    )
  }
  return null
}

/** Shared form body for both the Start/Skills modal and the Video workspace panel. */
export function FillInFields({
  skill,
  initial,
  project,
  videoId,
  submitLabel,
  busy,
  onSubmit,
  onTyped,
  onCancel,
}: {
  skill: Template
  initial?: Values
  project: string | null
  videoId?: string | null
  submitLabel: string
  busy: boolean
  onSubmit: (values: Values) => Promise<void>
  /** keeps it while the video is left */
  onTyped?: (values: Values) => void
  onCancel?: () => void
}) {
  const fields = skill.fields ?? []
  const [values, setValues] = useState<Values>(() => defaultValues(fields, initial))
  const [error, setError] = useState("")
  const [tracks, setTracks] = useState<Track[]>([])
  const allClips = useStore((s) => s.clips)
  const allFolders = useStore((s) => s.folders)
  const scope = videoId ? `video:${videoId}` : project ? `project:${project}` : "all"
  const scopes = useMemo(() => levels(videoId, project), [videoId, project])
  const clips = useMemo(() => visible(allClips, scopes), [allClips, scopes])
  const folders = useMemo(() => visibleFolders(scopes), [allFolders, scopes])

  useEffect(() => {
    setValues(defaultValues(fields, initial))
  }, [skill.slug, initial])

  useEffect(() => {
    void loadClips()
    void send<Track[]>("music").then(setTracks, () => {})
  }, [])

  const submit = async (e: FormEvent) => {
    e.preventDefault()
    if (busy) return
    setError("")
    try {
      await onSubmit(values)
    } catch (err) {
      setError((err as Error).message || $t`Something went wrong`)
    }
  }

  const selectedFolderId = useMemo(() => {
    const raw = values.folder ?? values.tiles
    if (raw && typeof raw === "object" && !Array.isArray(raw)) {
      const key = (raw as { folder?: string }).folder ?? ""
      return folders.find((f) => f.id === key || f.name === key)?.id ?? key
    }
    return ""
  }, [values, folders])

  return (
    <form className="fi-form" onSubmit={submit}>
      <div className="fi-fields">
        {fields.map((f) => (
          <div key={f.key} className="fi-field">
            <label className="fi-label">
              <span>{fieldLabel(f)}{f.required ? " *" : ""}</span>
            </label>
            <FieldInput
              field={f}
              value={values[f.key]}
              onChange={(v) => { setValues((prev) => { const next = { ...prev, [f.key]: v }; onTyped?.(next); return next }); setError("") }}
              clips={clips}
              folders={folders}
              tracks={tracks}
              scope={scope}
              disabled={busy}
              folderId={selectedFolderId}
            />
          </div>
        ))}
      </div>
      {error && <div className="err" role="alert">{error}</div>}
      <footer className="fi-footer">
        {onCancel && <button type="button" className="gh" disabled={busy} onClick={onCancel}>{$t`Cancel`}</button>}
        <Button type="submit" size="sm" loading={busy} icon={<Icon n="play" />}>{submitLabel}</Button>
      </footer>
    </form>
  )
}

/** What was changed in the form of a video, or in the window of a skill, and not made yet. */
const typed = new Map<string, Values>()

/** Modal dialog that creates a fill-in video without an agent. */
export function FillInDialog({ skill, project, done }: { skill: Template; project: string | null; done: () => void }) {
  const { d, exit, ruler } = useBox(done)
  const [busy, setBusy] = useState(false), [initial] = useState(() => typed.get(skill.slug))

  const submit = async (values: Values) => {
    setBusy(true)
    try {
      const created = await send<Video>("fill-in", { skill: skill.slug, values, project })
      typed.delete(skill.slug)
      exit(() => { done(); go("v/" + created.id) })
    } catch (err) {
      setBusy(false)
      throw err
    }
  }

  return createPortal(
    <dialog className="fi-dialog" {...ruler} ref={d} aria-label={skill.name}>
      <header className="fi-head">
        <div>
          <h2>{skill.name}</h2>
          <p>{skill.description}</p>
        </div>
        <button type="button" className="gh x_" aria-label={$t`Close`} onClick={() => exit()}><Icon n="x" /></button>
      </header>
      <FillInFields skill={skill} initial={initial} onTyped={(v) => typed.set(skill.slug, v)} project={project} submitLabel={$t`Make video`} busy={busy} onSubmit={submit} onCancel={() => exit()} />
    </dialog>,
    document.body,
  )
}

/** Single entry on the Start screen: offers direct fill-in skills (no agent needed) and handles carry.fillIn. */
/** `lead` stands before the skills. */
export function FillInEntry({ project }: { project: string | null }) {
  const templates = useStore((s) => s.templates)
  const fillInSkills = useMemo(() => templates.filter((t) => !!t.fields?.length), [templates])
  const [openSlug, setOpenSlug] = useState<string | null>(null)

  useEffect(() => {
    void loadTemplates().then(() => {
      if (carry.fillIn) {
        setOpenSlug(carry.fillIn)
        carry.fillIn = ""
      }
    })
  }, [])

  const active = fillInSkills.find((s) => s.slug === openSlug) ?? null
  if (!fillInSkills.length) return null

  return (
    <>
      <div className="fi-strip" role="group" aria-label={$t`Instant skills`}>
        <span className="fi-strip-label">{$t`Quick start`}</span>
        {fillInSkills.map((skill) => (
          <button type="button" key={skill.slug} className="sub sm" onClick={() => setOpenSlug(skill.slug)}>
            <Icon n="templates" />
            {skill.name}
          </button>
        ))}
      </div>
      {active && <FillInDialog skill={active} project={project} done={() => setOpenSlug(null)} />}
    </>
  )
}

/** Left pane replacement for a fill-in video in Workspace: shows live build jobs, Stop, and editable inputs. */
export function FillInPanel({ p }: { p: Video }) {
  const templates = useStore((s) => s.templates)
  const skill = templates.find((t) => t.slug === p.fill_in_skill) ?? null
  const [initial, setInitial] = useState<Values | undefined>(undefined)
  const [busy, setBusy] = useState(false)

  useEffect(() => {
    void loadTemplates()
    void send<Values>(`${p.id}/values`).then((v) => setInitial(typed.get(p.id) ?? v), () => setInitial(typed.get(p.id) ?? {}))
  }, [p.id, p.version])

  const update = async (values: Values) => {
    setBusy(true)
    try {
      const ok = await work("fill_in", { values })
      if (ok) { typed.delete(p.id); notify($t`Rebuilding video`) }
    } finally {
      setBusy(false)
    }
  }

  return (
    <section className="center th fi-panel" aria-label={skill?.name || $t`Skill inputs`}>
      <header className="dt">
        <b>{skill?.name || p.name}</b>
        <span className="r tt">{p.running ? $t`working` : $t`No agent needed`}</span>
      </header>
      <div className="flow fi-flow">
        {p.editing && (
          <div className="tl_">
            <JobList started={p.editing.started} jobs={p.editing.jobs ?? []} name="" />
          </div>
        )}
        {p.running && (
          <div className="fi-stop-row">
            <Spinner />
            <span>{$t`Building your video`}</span>
            <Button type="button" variant="secondary" size="sm" icon={<Icon n="stop" />} onClick={() => void work("stop")}>
              {$t`Stop`}
            </Button>
          </div>
        )}
        {p.error && <div className="errors"><Stuck p={p} /></div>}
        <ResultCard p={p} />
        {skill && initial !== undefined && (
          <FillInFields
            skill={skill}
            initial={initial}
            project={p.project ?? null}
            videoId={p.id}
            submitLabel={$t`Update video`}
            busy={busy || p.running}
            onSubmit={update}
            onTyped={(v) => typed.set(p.id, v)}
          />
        )}
      </div>
    </section>
  )
}
