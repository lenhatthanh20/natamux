# Natamux on a phone

The user guide moved to the site: https://natamux.dev/docs/guides/phone/

Data files: see `mobile/settings.json`, `mobile/devices.json` and `mobile/audit.log` in [data-inventory.md](data-inventory.md).

The phone page keeps one value in the phone's browser: `localStorage["natamux-theme"]` (`system`, `light` or `dark`), the theme picked in **This phone**. It is per phone and never sent to the Mac.

An unsent reply (one per task and terminal) and a Send back reason (one per task and stage) stay in the page's memory only, never in browser storage, as they may hold a secret. A reload drops them; sign out and a new pairing clear them.

An open task that is Done or Cancelled keeps its view. Any other open task that leaves the list goes back to the list.

The task list sorts needs-you first, then newest created first (ties by id), as the desktop sidebar's default **Newest** sort. An update never moves a row.

A failed row of `GET /tasks` carries `reason`, the first line of the last failure's reason (at most 200 characters), or `null` when that failure has none. The page shows it as `Failed: <reason>` in the error colour, two lines at most. A subtask under its parent has the same text as its `note`.
