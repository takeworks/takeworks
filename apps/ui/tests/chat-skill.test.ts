// Exercise the real chat continuation and library poller with an in-memory desktop.
import { test, expect, afterAll, beforeEach } from "bun:test"

const original = globalThis.fetch
Object.assign(globalThis, { localStorage: {}, window: globalThis, location: { hash: "" } })
const { routeSkill, chatSkill, insertSkill, dismiss, isReading } = await import("../src/lib/chat-skill")
const { patch } = await import("../src/lib/store")
const { unsent, START, keep } = await import("../src/lib/unsent")
const { viewLearning } = await import("../src/lib/learn-template")

const skill = { name: "Paper Cuts", slug: "paper", description: "Folded", ref_frames: ["frame"] }
const job = { id: "1", type: "learn", job: "Reading frames", slug: skill.slug }
const link = "https://www.youtube.com/shorts/VBWMmRE6gH8"
const calls: [string, any][] = []
let choice: unknown, result: unknown, failCreate = false, failPicture = false
beforeEach(() => {
  calls.length = 0
  failCreate = false
  failPicture = false
  dismiss(START)
  dismiss("open")
  patch({ learned: null, templates: [], ds: [] })
  result = { ...job, st: "done" }
})
globalThis.fetch = (async (url: string, init?: RequestInit) => {
  const body = typeof init?.body === "string" ? JSON.parse(init.body) : init?.body
  calls.push([url, body])
  if (url === "/api/chat-output") return Response.json(await choice)
  if (failPicture && url.startsWith("/api/new/picture?")) return Response.json({ error: "Upload interrupted" }, { status: 409 })
  if (url === "/api/new/next" || url.startsWith("/api/new/picture?")) return Response.json({})
  if (url.startsWith("/api/footage")) return Response.json([])
  if (url === "/api/templates") return Response.json([skill])
  if (url === "/api/create" && failCreate) return Response.json({ error: "Project missing" }, { status: 409 })
  if (url === "/api/create") return Response.json({ id: "new" })
  if (url.startsWith("/api/template-")) return Response.json([body ? { ...job, st: "running" } : result])
  throw Error(url)
}) as typeof fetch
afterAll(() => { globalThis.fetch = original })
const settle = () => Bun.sleep(5)

test("link, real error, retry and use without creating", async () => {
  choice = { learn_skill: true, url: link, idea: "" }
  expect(await routeSkill(START, link + " hãy học style làm video valorant của video này", [], {})).toBe(true)
  await settle()
  expect(calls.at(-1)).toEqual(["/api/template-jobs", { url: link }])
  expect(chatSkill(START)?.step).toBe("Reading frames")
  result = { ...job, st: "failed", error: "Cannot decode this file" }
  await viewLearning()
  await settle()
  expect(chatSkill(START)?.error).toBe("Cannot decode this file")
  chatSkill(START)?.retry!()
  await settle()
  result = { ...job, st: "done" }
  await viewLearning()
  await settle()
  expect(chatSkill(START)?.skill).toEqual(skill)
  insertSkill(START, skill.name)
  expect(unsent(START).text).toBe("#Paper Cuts ")
  expect(calls.some(([u]) => u === "/api/create")).toBe(false)
})

test("missing reference, attached file, busy job and named video", async () => {
  choice = { learn_skill: true, idea: "" }
  await routeSkill("open", "learn this style", [], {})
  expect(chatSkill("open")?.missing).toBe(true)
  const file = new File(["clip"], "demo.mp4")
  await routeSkill("open", "", [file], {})
  await settle()
  expect(calls.at(-1)).toEqual(["/api/template-file?name=demo.mp4", file])
  patch({ ds: [{ name: "Old film", id: "old" } as any] })
  await routeSkill(START, "make a skill from @Old film", [], {})
  await settle()
  expect(chatSkill(START)?.error).toContain("Another skill")
  await viewLearning()
  await settle()
  chatSkill(START)?.retry!()
  await settle()
  expect(calls.at(-1)).toEqual(["/api/template-jobs", { video: "old" }])
  await viewLearning()
  await settle()
  expect(calls.some(([u]) => u.includes("/open/") || u === "/api/create")).toBe(false)
})

test("both waits for success and creates exactly once, ordinary video falls through", async () => {
  dismiss(START)
  choice = null
  expect(await routeSkill(START, "làm video bằng #Name", [], {})).toBe(false)
  choice = { learn_skill: true, url: link, idea: "Explain ice" }
  await routeSkill(START, "learn and make", [], { project: "home" })
  await settle()
  expect(calls.some(([u]) => u === "/api/create")).toBe(false)
  await viewLearning()
  await settle()
  expect(calls.filter(([u]) => u === "/api/create")).toEqual([["/api/create", { idea: "#Paper Cuts Explain ice", project: "home", mode: "together" }]])
})

test("a different job cannot trigger the combined request", async () => {
  choice = { learn_skill: true, idea: "Explain ice" }
  await routeSkill(START, "learn and make", [], {})
  await routeSkill(START, link, [], {})
  await settle()
  result = { ...job, id: "other", st: "done" }
  await viewLearning()
  await settle()
  expect(chatSkill(START)?.error).toBe("Learning stopped")
  expect(calls.some(([u]) => u === "/api/create")).toBe(false)
})

test("an unrelated request releases the source question", async () => {
  choice = { learn_skill: true, idea: "" }
  await routeSkill("open", "learn this style", [], {})
  choice = null
  expect(await routeSkill("open", "make this faster", [], {})).toBe(false)
  expect(chatSkill("open")).toBeUndefined()
})

test("retrying video creation reuses the saved skill", async () => {
  choice = { learn_skill: true, url: link, idea: "Explain ice" }
  failCreate = true
  await routeSkill(START, "learn and make", [], {})
  await settle()
  await viewLearning()
  await settle()
  expect(chatSkill(START)?.error).toBe("Project missing")
  failCreate = false
  chatSkill(START)?.retry!()
  await settle()
  expect(chatSkill(START)?.skill).toEqual(skill)
  expect(calls.filter(([u, body]) => u === "/api/template-jobs" && body)).toHaveLength(1)
  expect(calls.filter(([u]) => u === "/api/create")).toHaveLength(2)
})

test("both composers show reading immediately and block a second send", async () => {
  for (const box of [START, "open"]) {
    const wait = Promise.withResolvers<null>()
    choice = wait.promise
    const first = routeSkill(box, "clone this style", [], {})
    expect(isReading(box)).toBe(true)
    expect(await routeSkill(box, "clone this style", [], {})).toBe("blocked")
    wait.resolve(null)
    expect(await first).toBe(false)
    expect(isReading(box)).toBe(false)
  }
  expect(calls).toHaveLength(2)
})

test("an explicit request stays in the composer after timeout and can be retried", async () => {
  const text = "make a skill from this video " + link
  keep(START, { text })
  choice = { error: "It took too long. Try again" }
  expect(await routeSkill(START, text, [], {})).toBe("blocked")
  expect(chatSkill(START)?.error).toBe(choice.error)
  expect(chatSkill(START)?.resubmit).toBe(true)
  expect(unsent(START).text).toBe(text)
  choice = { learn_skill: true, url: link, idea: "" }
  expect(await routeSkill(START, unsent(START).text, [], {})).toBe(true)
  await settle()
  await viewLearning()
  await settle()
  expect(chatSkill(START)?.skill).toEqual(skill)
  expect(calls.some(([u]) => u === "/api/create")).toBe(false)
})

test("stop targets the learning job and prevents a late combined creation", async () => {
  choice = { learn_skill: true, url: link, idea: "Explain ice" }
  await routeSkill("open", "learn then make", [], {})
  await settle()
  chatSkill("open")?.stop!()
  expect(calls.at(-1)).toEqual(["/api/template-jobs", { stop: job.id }])
  await settle()
  await viewLearning()
  await settle()
  expect(chatSkill("open")?.error).toBe("Learning stopped")
  expect(calls.some(([u]) => u === "/api/create")).toBe(false)
})

test("both carries files, music, project and frame into the new video before it starts", async () => {
  const reference = new File(["style"], "reference.mp4"), footage = new File(["scene"], "scene.mp4")
  const picture = new File(["image"], "sample.jpg")
  const files = [{ name: "script.txt", wording: "A short story", k: 1 }]
  keep("open", { files, music: { name: "song", code: "track" }, pictures: [{ file: picture, k: 2, url: "blob:sample" }], clips: [reference, footage] })
  Object.assign(globalThis, { XMLHttpRequest: class {
    upload = {}
    status = 200
    responseText = '{"id":"clip","name":"scene.mp4"}'
    url = ""
    onload!: () => void
    open(_: string, url: string) { this.url = url }
    setRequestHeader() {}
    send(body: File) { calls.push([this.url, body]); this.onload() }
  } })
  choice = { learn_skill: true, idea: "Explain ice" }
  await routeSkill("open", "learn and make", [reference, footage], { project: "project1", aspect: "16x9", skip_style: true })
  await settle()
  expect(calls.at(-1)).toEqual(["/api/template-file?name=reference.mp4", reference])
  expect(unsent("open").clips).toEqual([])
  expect(unsent("open").music).toBeNull()
  await viewLearning()
  await settle()
  expect(calls.filter(([u]) => u === "/api/create" || u.startsWith("/api/new/") || u.startsWith("/api/footage?"))).toEqual([
    ["/api/create", { project: "project1", aspect: "16x9", skip_style: true, idea: "#Paper Cuts Explain ice @scene.mp4", mode: "together", running: false, documents: [{ name: "script.txt", wording: "A short story" }], music_code: "track" }],
    ["/api/new/picture?name=sample.jpg", picture],
    ["/api/footage?name=scene.mp4&scope=video%3Anew", footage],
    ["/api/new/next", {}],
  ])
})

test("failed image upload resumes the same video with the default frame", async () => {
  const file = new File(["image"], "photo.jpg")
  keep(START, { pictures: [{ k: 3, file, url: "blob:test" }] })
  choice = { learn_skill: true, url: link, idea: "Explain ice" }
  failPicture = true
  await routeSkill(START, "learn and make", [], { default_aspect: "1x1" })
  await settle()
  await viewLearning()
  await settle()
  expect(chatSkill(START)?.error).toBe("Upload interrupted")
  expect(calls.some(([u]) => u.endsWith("/next"))).toBe(false)
  failPicture = false
  chatSkill(START)?.retry!()
  await settle()
  expect(calls.filter(([u]) => u === "/api/create")).toEqual([["/api/create", {
    default_aspect: "1x1", mode: "together", running: false, idea: "#Paper Cuts Explain ice",
  }]])
  expect(calls.at(-1)).toEqual(["/api/new/next", {}])
})
