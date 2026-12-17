# Natamux on a phone

Check on tasks and answer an agent from a phone, away from the Mac. The phone opens a small web page that the daemon serves. No app store, no paid service, no server to rent.

## Warnings first

- Mobile is **off by default**. Nothing listens and no files are made until you turn it on in **Settings → Phone** or run `natamux mobile on`.
- A work computer needs IT approval before you install a VPN such as Tailscale. Ask first. Do not use this on a work computer without that approval.

## Threat model

- The mobile listener binds `127.0.0.1` only. It never binds another address.
- The phone reaches it through a private WireGuard network (Tailscale, Headscale or your own WireGuard). Traffic is encrypted end to end. No third party can read it.
- A phone must pair first: a one-use code that ends after 5 minutes, then a device token in a `__Host-natamux_device` cookie (`HttpOnly; Secure; SameSite=Strict`). The daemon stores only the SHA-256 hash of the token.
- The daemon token and agent tokens do not work on the mobile listener. A request with a missing or wrong `Host`, or a `POST` with a missing or wrong `Origin`, is refused. So is a request with the header `Tailscale-Funnel-Request`: `tailscale funnel` by mistake never puts the page on the public internet.
- You can revoke any phone at once. In Strict security mode the listener is off.
- Known limits: any device on your tailnet can spend the 5 pairing tries and lock pairing for 60 seconds. Another local user could take port 4318 while the daemon is down (Tailscale Serve can target a `unix:` socket if this matters to you).

## Set up with Tailscale

The free Personal plan is enough. Install Tailscale on the Mac and on the phone, and sign in to the same account.

### In the desktop app

No terminal is needed, besides the one `tailscale serve` line. This is also the way on Windows: no PowerShell lines.

1. Open **Settings → Phone**. The **Set up** card shows the `tailscale serve` command for the current port; click **Copy** and run it once.
2. Turn **Phone page** on. The line under it says `Running on 127.0.0.1:4318`.
3. In **Allowed host names**, type `<machine>.<tailnet>.ts.net` and press Enter. Names are split by commas or spaces.
4. Click **Pair phone**. The code, **Copy** and the time left show. On the phone, open `https://<machine>.<tailnet>.ts.net`, type the code and a device name, then tap **Pair**. The page shows the new phone within about 3 seconds.

**Paired phones** lists each phone with **Revoke**. In Strict mode the page shows "Off in Strict mode": the switch, the fields and Pair phone are off, Revoke still works.

### With the CLI

Run `natamux mobile` in a terminal outside a task: in Terminal.app, iTerm or PowerShell, not in a Natamux task terminal. A task terminal holds an agent token, and the `/mobile` routes refuse it (403, "The agent token of a task reaches only that task").

1. On the Mac, give the phone an HTTPS address that points to the loopback port:

   ```sh
   tailscale serve --bg --https=443 http://127.0.0.1:4318
   ```

2. Turn mobile on and allow your host name:

   ```sh
   natamux mobile on --host <machine>.<tailnet>.ts.net
   ```

3. Make a pairing code:

   ```sh
   natamux mobile pair
   ```

4. On the phone, open `https://<machine>.<tailnet>.ts.net`. Type the code and a device name (up to 40 characters), then tap **Pair**.

The code works once and ends after 5 minutes. After 5 wrong tries the code is void and pairing is closed for 60 seconds.

### Add to the home screen

- iPhone: Safari, **Share**, **Add to Home Screen**.
- Android: Chrome, menu, **Add to Home screen**.

## Headscale or plain WireGuard

You do not need Tailscale's servers. Use Headscale, or plain WireGuard plus any local reverse proxy that gives the phone an HTTPS address and forwards to `http://127.0.0.1:4318`. The daemon side is the same: run `natamux mobile on --host <name>` with the name the phone uses.

## SSH fallback

For a raw shell, install an SSH app on the phone and connect to the Mac over your private network. Then use the `natamux` CLI there, for example `natamux mobile devices`. This needs no mobile listener.

## Lost phone

In the app: **Settings → Phone → Paired phones → Revoke**. With the CLI:

```sh
natamux mobile devices
natamux mobile revoke <id>
```

The revoke works on the next request of that phone, which then gets 401. To stop everything, run `natamux mobile off`.

## Strict mode

Strict security mode keeps all task data on the Mac. `natamux mobile on` is refused (403), and turning Strict on stops a running listener at once. The saved setting stays `on`, but the listener does not start again while Strict is on. After Strict ends, turn **Phone page** on again in Settings → Phone, or run `natamux mobile on`.

## What the phone can and cannot do

| Can | Cannot |
| --- | --- |
| Read open tasks (not Done or Cancelled), needs-you first | Create or delete tasks |
| Read the stage files of a task (text, up to 512 KB) | Edit files or move stages |
| Read the last 80 lines of the task's main terminal, as plain text | Open other terminals, type keys, resize |
| Reply: text of 1 to 4000 characters, sent to the agent in the main terminal (wakes a paused agent; refused when only a shell runs) | Use git, GitHub or settings |
| Sign out | Get push notifications |

Phone events (`pair`, `pair-failed`, `pair-locked`, `reply`, `revoke`, `logout`) are written to `mobile/audit.log`, whatever `data.auditLog` says: time, device id, task id, text length and result. A reply text, a code or a token is never logged. The log is capped at 1 MiB: past that it moves to `mobile/audit.log.1` (one old file, the older one is replaced). A wrong code while no pairing is active writes no line, and a lock writes one `pair-locked` line.

## CLI

Run these outside a task terminal (see above). **Settings → Phone** does the same.

| Command | What it does |
| --- | --- |
| `natamux mobile` | Shows on or off, port, hosts and device count |
| `natamux mobile on [--port N] [--host NAME]...` | Turns mobile on. Default port `4318`. `--host` adds an allowed host name, and can repeat |
| `natamux mobile off` | Turns mobile off |
| `natamux mobile pair` | Prints a pairing code and when it ends |
| `natamux mobile devices` | Lists paired phones |
| `natamux mobile revoke <id>` | Removes a phone |

Add `--json` to any of them for JSON output.

Data files: see `mobile/settings.json`, `mobile/devices.json` and `mobile/audit.log` in [data-inventory.md](data-inventory.md).
