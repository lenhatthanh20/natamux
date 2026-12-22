# Natamux on a phone

The user guide moved to the site: https://natamux.dev/docs/guides/phone/

Data files: see `mobile/settings.json`, `mobile/devices.json` and `mobile/audit.log` in [data-inventory.md](data-inventory.md).

The phone page keeps one value in the phone's browser: `localStorage["natamux-theme"]` (`system`, `light` or `dark`), the theme picked in **This phone**. It is per phone and never sent to the Mac.

An unsent reply (one per task and terminal) and a Send back reason (one per task and stage) stay in the page's memory only, never in browser storage, as they may hold a secret. A reload drops them; sign out and a new pairing clear them.

An open task that is Done or Cancelled keeps its view. Any other open task that leaves the list goes back to the list.

The task list sorts needs-you first, then newest created first (ties by id), as the desktop sidebar's default **Newest** sort. An update never moves a row.

`GET /tasks/:id/changes` answers `{ files, added, removed, changes }`: the files of the whole branch (`?scope=branch` of the desktop route, from the same kept list), at most 500 in `changes`, with totals over all of them. A change has `path`, `status`, `originalPath`, `added` and `removed`. No phone route gives the text or the diff of a changed file.

`POST /tasks/:id/interrupt` with `{ terminal }` types one Esc into that terminal. It answers 409 and types nothing unless a Codex runs there, its lane is `running` and its last hook left a turn open. The state is read right before the key, as Esc would reject a dialog. A 200 says that the key was sent; the `Interrupt` hook of Codex ends the turn. `stop` of a terminal in `GET /tasks/:id` says whether the route would type now.

A failed row of `GET /tasks` carries `reason`, the first line of the last failure's reason (at most 200 characters), or `null` when that failure has none. The page shows it as `Failed: <reason>` in the error colour, two lines at most. A subtask under its parent has the same text as its `note`.
