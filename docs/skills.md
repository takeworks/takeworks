# Skills

A skill teaches the agent one thing: a way to tell, a visual style, a caption look, or a rule. People call it with `#` and its name.

## The folder

```
paper-cut/
  SKILL.md               what it says, the only file a skill needs
  demo/1.jpg             up to six pictures of what it makes
  examples/page.html     a finished page the agent reads to learn how it was drawn
  reference/             frames and a list of the videos it was learned from
```

The folder name is its short name: lowercase letters, digits and dashes, up to 40 characters. Built-in skills are in [`skills`](../skills). Yours are in `library/skills` in the data folder of the app.

`examples` and `reference` stay on your computer. Sharing a skill sends `SKILL.md` and `demo` only.

To pass a skill on without the community, open it and choose **Save as folder**. Whoever gets the folder opens Skills, New skill, **Add from a folder**.

## SKILL.md

```md
---
name: SafeZone
description: Keep words clear of the TikTok, Reels and Shorts buttons
---
## Rules
For a vertical video, every word stays between y=212 and y=1520.
```

Each part goes to the step that needs it. A skill has at least one.

| Part | Type in the app | What it changes |
|---|---|---|
| `## Story` | Story | The script, and the pace of the pictures |
| `## Look` | Style | What is drawn |
| `## Captions` | Captions | How the words on screen look |
| `## Rules` | Rule | The whole video, on top of any style |

A part can have up to 4000 characters. Do not use other headings inside it.

The header needs `name` and `description`. These are optional:

| Field | What it is |
|---|---|
| `version`, `author`, `license` | Shown on the skill's page |
| `needs` | What the user has to bring, separated by `;` |
| `files` | How many files of a linked folder it can use, up to 20. The usual number is 6 |
| `palette` | Main colors, as `#RRGGBB` separated by spaces |
| `name_vi`, `description_vi` | Vietnamese name and description |

## Several skills at once

`#PaperCut #ThreeIdeas #SafeZone` works:

- Different parts add up.
- For Story, Look and Captions, the last skill that has the part wins.
- Every rule holds.
- What the user writes in the message comes before any skill.

A skill holds text and pictures only. It cannot run code.

## Fill-in skills (built-in only)

A built-in skill shipped in `skills/` may carry a fixed HTML page that the app fills in from JSON, so no agent is required to make the video and no HTML is written by an agent or the user.

```text
memory-wall/
  SKILL.md       skill header and short look description
  fields.json    typed inputs, defaults, limits and agent help
  page.html      the fixed page filled from values.json
  demo/1.jpg     demo pictures
```

Only built-in skills may carry `page.html`. Community skills and folders added with **Add from a folder** can never supply a page of their own.

### `fields.json`

`fields.json` holds `{ "fields": [ ... ] }`. Each field has:

| Key | What it is |
|---|---|
| `key` | Field name in `values.json` |
| `label`, `label_vi` | Label shown in the app form |
| `type` | `text`, `number`, `choice`, `colour`, `seconds`, `file`, `files` or `groups` |
| `help` | One line of guidance for an agent filling the field |
| `default` | Value applied when omitted |
| `required` | Whether a non-empty value is required |
| `accept` | Allowed media kinds for `file` or `files` (`video`, `image`, `audio`) |
| `min`, `max` | Bounds for `number`/`seconds`, or character length for `text` |
| `min_items`, `max_items` | Item count limits for `files` or `groups` |
| `options` | Allowed `{ "value", "label", "label_vi" }` items for `choice` |
| `fields` | Nested field definitions for `groups` (such as chapters) |

### `values.json`

Each video made from a fill-in skill stores its validated inputs in `values.json` in the video folder. The app checks every known field against `fields.json`, refuses invalid values with a plain reason, fills in defaults, and preserves unknown keys so newer skill fields are never lost. An agent invoked with `#SkillName` fills the same JSON fields and produces the same page.
