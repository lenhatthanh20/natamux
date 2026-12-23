# Natamux on a phone

The user guide moved to the site: https://natamux.dev/docs/guides/phone/

Data files: see `mobile/settings.json`, `mobile/devices.json`, `mobile/push-signing.der` and `mobile/audit.log` in [data-inventory.md](data-inventory.md).

The phone page keeps one value in the phone's browser: `localStorage["natamux-theme"]` (`system`, `light` or `dark`), the theme picked in **This phone**. It is per phone and never sent to the Mac.

An unsent reply (one per task and terminal) and a Send back reason (one per task and stage) stay in the page's memory only, never in browser storage, as they may hold a secret. A reload drops them; sign out and a new pairing clear them.

An open task that is Done or Cancelled keeps its view. Any other open task that leaves the list goes back to the list.

The task list sorts needs-you first, then newest created first (ties by id), as the desktop sidebar's default **Newest** sort. An update never moves a row.

`GET /tasks/:id/changes` answers `{ files, added, removed, changes }`: the files of the whole branch (`?scope=branch` of the desktop route, from the same kept list), at most 500 in `changes`, with totals over all of them. A change has `path`, `status`, `originalPath`, `added` and `removed`. No phone route gives the text or the diff of a changed file.

`POST /tasks/:id/interrupt` with `{ terminal }` types one Esc into that terminal. It answers 409 and types nothing unless a Codex runs there, its lane is `running` and its last hook left a turn open. The state is read right before the key, as Esc would reject a dialog. A 200 says that the key was sent; the `Interrupt` hook of Codex ends the turn. `stop` of a terminal in `GET /tasks/:id` says whether the route would type now.

`wait` of a terminal in `GET /tasks/:id` is a number while an agent on no stage of the current step waits for the user, else `null`; a plain shell has no `wait`. Each wait gets a new number. Such an agent writes no event, so its question has no id in `question`. The page compares the number, to tell a text typed for an older question, and never sends it. Two questions with no hook between them count as one wait.

A failed row of `GET /tasks` carries `reason`, the first line of the last failure's reason (at most 200 characters), or `null` when that failure has none. The page shows it as `Failed: <reason>` in the error colour, two lines at most. A subtask under its parent has the same text as its `note`; one that waits for an answer has its question there. In a group of parallel stages, only the stages that failed or wait count.

Alerts (Web Push), one switch per phone, off by default:

- `GET /push` answers `{ on, publicKey }`: whether this phone gets alerts, and the VAPID public key for `pushManager.subscribe`. The first call makes `mobile/push-signing.der`. The page calls it only after a tap on the switch, or when its browser holds a subscription.
- `POST /push` with `{ endpoint }` turns alerts on, `{ endpoint: null }` turns them off. 400 for an address that is not one of the known push services (`push_send.rs`), 409 when the network settings refuse alerts.
- `waits.rs` starts a timer of 3 minutes when a task starts to wait, and ends it when the wait ends. Another stage is another wait. After a restart, a young wait goes on from the task's last update, and an older one gets no second alert.
- A push has no payload, so it needs a signature (ES256) but no encryption. `sw.js` shows a fixed text. 404 or 410 from the push service turns the switch of that phone off.
- Not tested on a real phone yet: that iOS and Android deliver an empty push, and that a tap opens the page from the home screen.
