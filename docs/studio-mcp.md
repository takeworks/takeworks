# Editing in Studio over MCP

Open Settings → Tools and connections, turn on MCP server and copy the address into a trusted client on the same computer. Keep TakeWorks open. A connected client can read video content and change projects. Use `list_videos` to find a video ID and `get_video` to check its status. If the status is `waiting_for_user`, answer in TakeWorks.

For a new video, pass `aspect_ratio` to `create_video`, for example `"18:9"` (2160 × 1080) or `"9:18"` (1080 × 2160). Check `aspect_ratio` in `get_video` before editing.

## Inspect and edit a timeline

1. Call `get_timeline` with `{"video":"demo"}`. Use the returned item IDs, revision, length and pictures per second. A scripted video needs scenes before its timeline is available.
2. Call `get_frame` with `{"video":"demo","frame":90}` for a JPEG. Frames start at zero. The first preview of generated scenes can take time to render.
3. Call `edit_timeline` with the current revision as `base`. This example assumes an item spanning frames 90 through 150 and revision 4.

```json
{
  "video": "demo",
  "base": 4,
  "operations": [
    {"do": "key", "id": "i3", "at": 90, "scale": 1},
    {"do": "key", "id": "i3", "at": 150, "scale": 1.4},
    {"do": "add_text", "words": "Hello", "start": 90, "length": 60}
  ]
}
```

Studio accepts 1 to 200 operations per batch. Use `get_timeline` again after an edit or a revision conflict. Check the changed frames before exporting. Each batch is one history entry. `undo` and `redo` take a video ID and operate on the shared Studio history, including edits made in the app.

## Narration and assets

- Use `list_voices` with `{"language":"vi"}` or `{"language":"en"}`. If the local pack is missing, call `install_voice` with the same language and check `installed` again after the download.
- On a video with a finished Vietnamese script, `set_voice` accepts `{"video":"demo","id":"free"}` for Thiện Minh. No ElevenLabs key is required. Use an English voice ID for English scripts. Use `off` for silence. A paid choice asks for approval in the app. Changes may rerun dependent jobs.
- `record_voice` runs the current audio step. Use `set_voice` to switch narration on first. Manual timelines, recordings, cuts and beat montages do not support this scripted narration switch.
- `update_script` takes the current array of lines as `base` and the replacement array as `script`. Include the video ID.
- Pair `list_music` with `set_music` using a track code. Pair `list_templates` with `apply_template` using a slug. Applying a template sends the same tagged message as the app and may invoke the configured agent.

## Pre-publish redaction & quality verification

- Use `edit_timeline` with `{"do":"bleep","words":["secret","john doe"],"style":"tone"}` (or `"style":"mute"`, or explicit frame `"ranges":[{"start":60,"end":90}]`) to censor spoken words without shifting video timing. Use `{"do":"blur_faces","ids":["i3"],"mode":"all"}` or `"mode":"others"` (keep the primary speaker sharp, blur bystanders; `"mode":"off"` clears it).
- After `export_video`, call `verify_video` with `{"video":"demo"}` (optional `target_lufs`, `lufs_tolerance`, `max_true_peak_dbtp`, `require_audio`, `include_strip: true`) to get structured stream, A/V drift, LUFS loudness, true-peak clipping, black/frozen frame checks, and (on re-export) a before/after comparison strip JPEG.
