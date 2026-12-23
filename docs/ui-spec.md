# Natamux UI spec v1

Status: draft for the owner. Date: 2026-10-09.
Inputs: `orca.md`, `vscode-guidelines.md`, `vscode-live.md`, `audit-navigation.md` (NAV-*), `audit-workspace.md` (WS-*), `audit-responsive.md` (RA-*), and the native app. This spec was written against the web dashboard, which was removed on 2026-11-19. It is now the behaviour spec of the native app; no React component is a source of truth. File names below (`.tsx`, `packages/web/...`) are history.
Rules from AGENTS.md that bind this spec: no code or text copied from Orca (ideas only); keep dependencies few (no new package without the owner's OK); `pnpm` only; build order in `docs/plan-tech-stack.md` section 10 (this is all step 4/6/7 polish, no skipping ahead to the Electron shell; the title bar is made "Electron-ready" but runs in the browser now).

Notation: `Mod` = Cmd on macOS, Ctrl on Windows. Sizes are CSS px at 100% zoom. "Main width" = width of the `<main>` element, not the window.

---------------------------------------------------------------------

## 1. Principles

1. **Who needs me, in 3 seconds.** From any screen, at any width, the user sees how many tasks wait for them and which ones, without scrolling or opening anything. Needs-you count lives in the title bar, the status bar, the document title and system notifications; the sidebar tree shows each waiting workspace as a card. A waiting agent's question is shown as text, not hidden in an activity log.
2. **Color means state.** Chrome is neutral gray. The 9 task states own the only strong hues. The blue accent is reserved for focus, keyboard selection, links and progress. Primary buttons are neutral (inverted ink), not blue. If something is colored, it is telling you something.
3. **Keyboard first, mouse friendly.** Every action is a command in the palette (Mod+K). Frequent actions have one key. Every shortcut is visible where the action lives (tooltip, menu row, palette row). A terminal never loses a key it needs.
4. **Calm density.** 13px body, 28px controls, 44px two-line rows. Quiet hover (a 5% wash), no movement, no reordering under the pointer, no layout jump when a status line appears. Live data updates in place.
5. **The work keeps the space.** The terminal and the diff are the product. Side panels yield first: they overlay, collapse or become pages before the work area drops below its minimum (terminal 480px, diff 560px).
6. **Say what happens, in plain words.** Buttons are verbs. Disabled controls say why. Errors say how to fix. Destructive actions confirm and say what is kept. No jargon ("PORT is the first", "Fan out").
7. **One system.** One token set for light and dark, one component per job, one focus ring, one time format. Monaco and xterm follow the app theme, not the OS.
8. **Works at every size.** From 390px phones to 2560px monitors. Nothing is ever clipped without a visible hint (fade, "+N", scrollbar).

---------------------------------------------------------------------

## 2. Design tokens

All tokens lived in the web `styles.css` (removed); the native app has its own theme tokens. Raw values on `:root` (light) and `:root[data-theme="dark"]`. Tailwind names come from `@theme inline` (`--color-<name>: var(--<name>)`), so `bg-surface`, `text-ink-2`, `border-line` etc. work. Existing names are kept where they exist, to limit churn.

### 2.1 Fonts

| Token | Value | Use |
|---|---|---|
| `--font-sans` | `"Inter Variable", ui-sans-serif, system-ui, -apple-system, "Segoe UI", sans-serif` | all UI text. Inter at 13px is the UI font of JetBrains IDEs |
| `--font-mono` | `"Geist Mono Variable", ui-monospace, "SF Mono", "Cascadia Mono", Menlo, Consolas, monospace` | ids, branches, paths, hashes, ports, +/- counts, kbd |
| terminal (`TERMINAL_FONT` in `lib/fonts.ts`) | `"JetBrains Mono Variable", "Symbols Nerd Font Mono"`, then the `--font-mono` stack | terminals and code views (Monaco diff and file). The icon font is bundled (`src/assets/fonts`) and loads on the first icon |
| body features | `font-feature-settings: "ss01", "cv11"; font-variant-numeric: tabular-nums; -webkit-font-smoothing: antialiased` | already set, keep |

- Both fonts are already installed (`@fontsource-variable/geist`, `geist-mono`). No new font package.
- Mono is for machine text only. Times, counts in prose and labels stay sans.
- Weights: 400, 500, 600 only. No 700.

### 2.2 Type scale

Defined in `@theme` so Tailwind classes map 1:1. Each size has exactly one line height (fixes RA-19).

| Role | Class | Size / line height | Weight | Tracking | Where |
|---|---|---|---|---|---|
| display | `text-xl` | 20 / 28 | 600 | -0.01em | sign-in title, empty-state hero title |
| title-lg | `text-lg` | 16 / 24 | 600 | -0.01em | non-task large headings |
| title | `text-md` (new) | 15 / 22 | 600 | -0.005em | view titles ("All tasks"), dialog title, palette input text |
| body | `text-sm` (= body default) | 13 / 20 | 400 | 0 | default text |
| body-strong | `text-sm font-medium` | 13 / 20 | 500 | 0 | buttons, tabs, menu items |
| label | `text-xs font-medium` | 12 / 16 | 500 | 0 | field labels, table headers, chip text |
| meta | `text-xs text-muted` | 12 / 16 | 400 | 0 | second lines, times, helper text |
| caps | `text-2xs font-semibold uppercase tracking-[0.06em]` | 11 / 14 | 600 | +0.06em | section headers (sidebar, details, palette groups) |
| micro | `text-2xs font-medium` | 11 / 14 | 500 | 0 | count badges, kbd |
| mono-meta | `font-mono text-xs` | 12 / 16 | 400 | 0 | ids, branches, paths |
| code | Monaco | 12 / 18 | 400 | 0 | diff |
| terminal | xterm | 13, lineHeight 1.3 | 400 | 0 | terminal |

Task titles use weight 400 at every size and in every state, including search matches. State glyphs and the unseen dot still show which tasks need attention.

`@theme` values: `--text-2xs: 0.6875rem; --text-2xs--line-height: 0.875rem; --text-xs: 0.75rem; --text-xs--line-height: 1rem; --text-sm: 0.8125rem; --text-sm--line-height: 1.25rem; --text-md: 0.9375rem; --text-md--line-height: 1.375rem; --text-lg: 1rem; --text-lg--line-height: 1.5rem; --text-xl: 1.25rem; --text-xl--line-height: 1.75rem`. `body { font-size: var(--text-sm); line-height: var(--text-sm--line-height) }`.

Rules: nothing below 11px. 11px only for caps labels, badges and kbd. Hierarchy comes from weight and color, not more sizes.

**UI size setting** (answers RA-18 without making every screen less dense): `html { font-size: calc(16px * var(--ui-zoom)) }`, `--ui-zoom` = 0.92 (Compact, 12px body), 1 (Default, 13px), 1.077 (Large, 14px). All sizes are rem, so the whole UI scales. xterm and Monaco font sizes read `13 * zoom` and `12 * zoom`. Stored in localStorage `natamux.ui-size`. The native app adds a zoom level on top (`zoomLevel` in `view.json`, -3 to +5, set by `Mod+=` / `Mod++`, `Mod+-`, `Mod+0`): its zoom is the UI size zoom times `1 + 0.1 * level`, and a picked terminal font scales by the same factor.

### 2.3 Color tokens

Contrast = WCAG 2.x ratio, computed with the script in the study folder (`tools/contrast.py`). Text needs >= 4.5:1, UI boundaries and focus >= 3:1. "on X" = the surface that text sits on.

#### Surfaces

| CSS variable | Tailwind | Dark | Light | Use |
|---|---|---|---|---|
| `--shell` | `bg-shell` | `#0c0d0f` | `#f3f4f6` | title bar, status bar, window canvas behind parts |
| `--sidebar` | `bg-sidebar` | `#0c0d0f` | `#f3f4f6` | sidebar (same as shell: chrome reads as one frame) |
| `--canvas` | `bg-canvas` | `#111214` | `#fafafb` | main area background, diff background |
| `--surface` | `bg-surface` | `#16171a` | `#ffffff` | cards, table, details panel, pane headers |
| `--raised` | `bg-raised` | `#1c1d21` | `#f6f7f9` | secondary buttons, segmented track, kbd |
| `--popover` | `bg-popover` | `#1c1d21` | `#ffffff` | menus, tooltips (dark), toasts, dialogs, palette |
| `--input` | `bg-input` | `#0f1012` | `#ffffff` | text fields, selects, textareas (sunken in dark) |
| `--terminal` | `bg-terminal` | `#0f1219` | `#f7f9fd` | terminal body (sunken) |
| `--scrim` | `bg-scrim` | `rgb(0 0 0 / 0.5)` | `rgb(15 17 20 / 0.32)` | behind dialogs, drawers on small screens |
| `--skeleton` | `bg-skeleton` | `rgb(255 255 255 / 0.06)` | `rgb(20 24 31 / 0.06)` | loading bars |
| `--badge` | `bg-badge` | `#2a2c31` | `#e6e8ec` | count badges |

#### Text

| CSS variable | Tailwind | Dark | Contrast (dark) | Light | Contrast (light) |
|---|---|---|---|---|---|
| `--ink` | `text-ink` | `#e6e7ea` | shell 15.7, canvas 15.2, surface 14.5, raised 13.6 | `#17191d` | shell 16.0, canvas 16.9, surface 17.6 |
| `--ink-2` (new) | `text-ink-2` | `#b4b7be` | shell 9.7, surface 8.9, raised 8.4, badge 7.0 | `#3f444c` | shell 8.9, surface 9.8, badge 8.0 |
| `--muted` | `text-muted` | `#8d919a` | shell 6.2, canvas 5.9, surface 5.7, raised 5.3, hover-on-raised 4.7, selected row 5.2 | `#5f6570` | shell 5.3, canvas 5.6, surface 5.9, raised 5.5, accent selection 5.0 |
| `--placeholder` (new) | `placeholder:text-placeholder` | `#7d818a` | input 4.9, surface 4.6 | `#6b717c` | white 4.9 |
| `--faint` (new) | `text-faint` | `#5c6068` | shell 3.1 (icons and lines only, never text) | `#a3a8b0` | 2.4 (decoration only) |
| `--link` (new) | `text-link` | `#8fb0ff` | shell 9.1, surface 8.4 | `#2448b8` | shell 7.1, surface 7.8 |

Disabled text uses `opacity: 0.5` on the control (exempt from contrast by WCAG, but the reason is shown, see 4.1).

#### Lines and controls

| CSS variable | Tailwind | Dark | Light | Contrast | Use |
|---|---|---|---|---|---|
| `--line` | `border-line` | `#26282d` | `#e3e5e9` | dark 1.3 on shell (was 1.23, NAV-30) | dividers inside a surface |
| `--line-strong` | `border-line-strong` | `#363940` | `#cfd3d9` | dark 1.7, light 1.4 | part borders, popover borders, pane borders |
| `--control` (new) | `border-control` | `#3d4048` | `#c2c7cf` | dark 1.8 on surface | input/select/secondary button border |
| `--control-hover` (new) | `border-control-hover` | `#4a4e57` | `#aab0b9` | 2.2 | hovered control border |
| `--contrast-border` (new) | `border-contrast` | `transparent` | `transparent` | becomes `#8d919a` / `#5f6570` (6.0 / 5.9) under `@media (prefers-contrast: more)` | extra outline on controls, rows, panes, popovers |

Control borders alone are below 3:1 (same as VS Code and Orca). Controls are identified by fill + label + placeholder. Users who need more get `prefers-contrast: more`, which turns `--contrast-border` on and swaps `--control` to the contrast value.

#### Interaction states

| CSS variable | Tailwind | Dark | Light | Use |
|---|---|---|---|---|
| `--hover` | `bg-hover` | `rgb(255 255 255 / 0.05)` | `rgb(20 24 31 / 0.04)` | pointer over a row/ghost control |
| `--active` (new) | `bg-active` | `rgb(255 255 255 / 0.08)` | `rgb(20 24 31 / 0.07)` | pressed |
| `--selected` | `bg-selected` | `rgb(255 255 255 / 0.08)` | `rgb(20 24 31 / 0.07)` | selected row when its list is NOT focused; current workspace |
| `--selection-active` (new) | `bg-selection-active` | `color-mix(in srgb, var(--accent) 18%, transparent)` | `color-mix(in srgb, var(--accent) 12%, transparent)` | selected row when its list HAS focus (ink 11.9 / 13.6; muted 4.7 / 5.0) |
| `--focus` (new) | `outline-focus` | `#7aa2ff` | `#2f5fe0` | focus ring: 7.8 on shell, 7.2 on surface / 5.0 on shell, 5.5 on white; 5.9 on selection-active |
| `::selection` | — | `color-mix(in srgb, var(--accent) 35%, transparent)` | same | text selection (keep) |

#### Accent, danger, signal

| CSS variable | Dark | Light | Contrast |
|---|---|---|---|
| `--accent` | `#7aa2ff` | `#2f5fe0` | as text: dark 7.5 on canvas; light 5.3 on canvas |
| `--accent-hover` (new) | `#93b4ff` | `#2650c4` | — |
| `--accent-fg` (new) | `#0b1020` | `#ffffff` | text on accent fill: 7.6 / 5.5; on hover 9.2 / 6.9 |
| `--danger` (button fill) | `#c93a2b` | `#b42318` | white text 5.1 / 6.6 |
| `--danger-text` (new) | `#ff8577` | `#b42318` | dark 7.6 on surface; light 6.6 on white |
| `--signal` (needs you) | `#f5b54a` | `#8a5300` | dark 10.7 on shell, 9.7 on signal-soft; light 5.8 on shell, 5.3 on signal-soft (was 3.0 / 3.2, RA-12) |
| `--signal-soft` | `rgb(245 181 74 / 0.07)` | `rgb(217 144 15 / 0.10)` | background of needs-you areas |
| `--signal-line` (new) | `rgb(245 181 74 / 0.28)` | `rgb(217 144 15 / 0.35)` | 1px ring/top bar of needs-you areas |

Primary button = `bg-ink text-canvas` (dark 15.2, light 17.6). Hover = ink at 85% (dark 11.1).

#### Task state colors

One `data-state` attribute drives chip, dot, glyph, board column and filter. `--chip-fg` is text and glyph color; `--chip-bg` is the chip fill. All pairs >= 4.5 (fixes RA-10, RA-11).

| State | Dark fg / bg | fg on chip / on shell | Light fg / bg | fg on chip / on shell |
|---|---|---|---|---|
| draft | `#9a9ea6` / `#1d1f23` | 6.1 / 7.2 | `#5f6570` / `#eceef1` | 5.0 / 5.3 |
| ready | `#6cc4d6` / `#13262b` | 7.8 / 9.7 | `#0b6274` / `#e0f1f5` | 6.0 / 6.3 |
| running | `#8fb0ff` / `#172140` | 7.4 / 9.1 | `#2448b8` / `#e4ebff` | 6.5 / 7.1 |
| idle | as draft (native app: Zed `ignored`) | | | |
| needs-input | `#f5b54a` / `#33260f` | 8.1 / 10.7 | `#8a5300` / `#fdefd0` | 5.6 / 5.8 |
| review | `#b9a4ff` / `#241d3d` | 7.5 / 9.1 | `#5634b8` / `#ede7fc` | 6.8 / 7.4 |
| blocked | `#f08fb3` / `#331a26` | 7.1 / 8.6 | `#a33b62` / `#f9e4ec` | 5.2 / 5.7 |
| failed | `#ff8577` / `#3a1a17` | 6.6 / 8.2 | `#b0321f` / `#fbe3de` | 5.2 / 5.7 |
| done | `#6fd19a` / `#142a1e` | 8.2 / 10.4 | `#1c7442` / `#e1f3e8` | 5.0 / 5.3 |
| cancelled | `#8d919a` / `#1d1f23` | 5.2 / 6.2 (was 2.1-3.3) | `#5f6570` / `#eceef1` | 5.0 / 5.3 (was 2.0-3.3) |

Running (blue) and needs-input (amber) are far apart in hue, so "working" never reads as "needs you". Idle (an agent that ended its turn without a question) is grey and not in Needs you: no red, no Answer button. The native app rings once and counts an unseen idle task on the Dock (4.12).

#### Project colors

Each project gets one of six colors from a hash of its id (`features/sidebar/project-color.ts`), so the color stays the same with nothing stored. No amber or red, so a project color never reads as needs-you or failed. Contrast is the worst case: as the count text on its 10% tint, over the band at 20% (hover), over the card.

| CSS variable | Dark | Light | Contrast (dark / light) |
|---|---|---|---|
| `--project-0` teal | `#4fd1c0` | `#0a5a54` | 5.4 / 4.9 |
| `--project-1` violet | `#b39bff` | `#5b2fb0` | 4.7 / 5.0 |
| `--project-2` fuchsia | `#f08ad0` | `#8e1f6c` | 4.8 / 4.8 |
| `--project-3` green | `#9ad65a` | `#2f5f0b` | 5.6 / 4.7 |
| `--project-4` sky | `#5cc0f0` | `#065580` | 5.1 / 4.8 |
| `--project-5` indigo | `#9fa0ff` | `#3f3bb4` | 4.7 / 5.0 |

#### Diff and git

| CSS variable | Dark | Light | Contrast |
|---|---|---|---|
| `--add` (text) | `#6fd19a` | `#1a7a42` | dark 10.1 on canvas, 8.2 on add-bg; light 5.2 on canvas, 4.7 on add-bg (was 3.9, RA-14) |
| `--remove` (text) | `#ff8577` | `#b42318` | dark 7.9 / 6.6 on remove-bg; light 6.3 / 5.7 |
| `--add-bg` (new) | `rgb(46 160 67 / 0.16)` | `rgb(46 160 67 / 0.12)` | ink on it: 12.4 / 15.5 |
| `--remove-bg` (new) | `rgb(248 81 73 / 0.16)` | `rgb(248 81 73 / 0.12)` | ink on it: 12.7 / 15.2 |
| `--add-word` (new) | `rgb(46 160 67 / 0.32)` | `rgb(46 160 67 / 0.28)` | changed words inside a line |
| `--remove-word` (new) | `rgb(248 81 73 / 0.32)` | `rgb(248 81 73 / 0.28)` | |
| `--modified` (new) | `#e8c15a` | `#8a5a00` | file status letter M (11.4 / 5.7) |
| `--renamed` (new) | = `--accent` | = `--accent` | file status letter R |

#### Tooltip, scrollbar

| CSS variable | Dark | Light |
|---|---|---|
| `--tooltip-bg` | `#2a2c31` + 1px `--line-strong` | `#24272d` (inverted) |
| `--tooltip-fg` | `#e6e7ea` (11.3) | `#ffffff` (15.0) |
| `--scroll` | `rgb(255 255 255 / 0.14)` | `rgb(20 24 31 / 0.20)` |
| `--scroll-hover` | `rgb(255 255 255 / 0.26)` | `rgb(20 24 31 / 0.36)` |

#### Terminal ANSI palettes (xterm `ITheme`)

The "Night" palette, picked from four designs in `docs/design-terminal-look.md` (2026-10-12). Ratios are against the background. Set `minimumContrastRatio: 4.5` too, so any app color is pushed to readable (fixes WS-11). Dark black is a background color in practice; its 1.7 is fine because the ratio option lifts it when used as text.

| | Dark (on `#0f1219`) | Light (on `#f7f9fd`) |
|---|---|---|
| background / foreground | `#0f1219` / `#d6dcf0` (13.7) | `#f7f9fd` / `#1b2238` (15.0) |
| cursor / cursorAccent | `#7aa2ff` / `#0f1219` | `#2f5fe0` / `#f7f9fd` |
| selectionBackground / selectionInactiveBackground | `#7aa2ff47` / `#7aa2ff21` | `#2f5fe030` / `#2f5fe018` |
| black / brightBlack | `#343b52` (1.7) / `#7c86a8` (5.2) | `#262d45` (12.9) / `#5d6684` (5.4) |
| red / brightRed | `#f7768e` (7.1) / `#ff9bae` (9.4) | `#c4304f` (5.1) / `#b02a46` (6.1) |
| green / brightGreen | `#8fd694` (10.9) / `#aee6b2` (13.2) | `#2c7a3a` (5.0) / `#256c33` (6.1) |
| yellow / brightYellow | `#e6c07b` (10.9) / `#f0d39d` (12.9) | `#8c5f00` (5.3) / `#7b5300` (6.5) |
| blue / brightBlue | `#7aa2ff` (7.5) / `#a6c1ff` (10.4) | `#2f5fe0` (5.2) / `#2448b8` (7.4) |
| magenta / brightMagenta | `#bb9af7` (8.1) / `#d2bbfa` (10.9) | `#7c4dd6` (5.1) / `#6a3ec2` (6.5) |
| cyan / brightCyan | `#6fd0e0` (10.5) / `#9ce0eb` (12.7) | `#0b6a80` (5.9) / `#095c6f` (7.2) |
| white / brightWhite | `#b8c0dc` (10.4) / `#e8ecf8` (15.9) | `#5d6684` (5.4) / `#1b2238` (15.0) |

The terminal follows the app theme (RA-17). A setting "Terminal: always dark" is P2.

#### Monaco themes (`features/files/monaco-setup.ts`)

Dark `natamux-dark` (base `vs-dark`): `editor.background #111214`, `editorGutter.background #111214`, `editorLineNumber.foreground #6b6f78`, `editorLineNumber.activeForeground #b4b7be`, `editor.lineHighlightBackground #00000000`, `diffEditor.insertedLineBackground #2ea04329`, `diffEditor.removedLineBackground #f8514929`, `diffEditor.insertedTextBackground #2ea04352`, `diffEditor.removedTextBackground #f8514952`, `diffEditorGutter.insertedLineBackground #2ea0434d`, `diffEditorGutter.removedLineBackground #f851494d`, `diffEditor.diagonalFill #ffffff0d`, `diffEditor.unchangedRegionBackground #16171a`, `scrollbarSlider.background #ffffff24`, `scrollbarSlider.hoverBackground #ffffff42`, `editorWidget.background #1c1d21`, `editorWidget.border #363940`, `focusBorder #7aa2ff`.
Light `natamux-light` (base `vs`): `editor.background #ffffff`, gutter `#ffffff`, line numbers `#8a9099` / active `#3f444c`, inserted line `#2ea0431f`, removed line `#f851491f`, inserted text `#2ea04347`, removed text `#f8514947`, gutters `#2ea04333` / `#f8514933`, unchanged region `#f6f7f9`, sliders `#14181f33` / `#14181f5c`, focus `#2f5fe0`.
The current dark theme background `#101e2d` (blue) is replaced.

### 2.4 Spacing

Tailwind's 4px base (`--spacing: 0.25rem`) stays. Allowed steps: 2, 4, 6, 8, 10, 12, 16, 20, 24, 32, 40, 48. No 6.4 (`0.4rem`, RA-22: change to `gap-1.5`).

| Where | Value |
|---|---|
| icon to text, dense rows | 6 (`gap-1.5`) |
| icon to text, buttons | 6 |
| between controls in a toolbar | 4 (icon buttons) / 8 (text buttons) |
| row inner padding x | 8 |
| control padding x | 10 (28px) / 12 (32px) |
| panel padding | 16 |
| dialog padding | 20 |
| between sections | 16 (panel) / 24 (page) |
| sidebar outer gutter | 8 |

### 2.5 Radii

Tailwind defaults already match: `rounded-sm` 4, `rounded-md` 6, `rounded-lg` 8, `rounded-xl` 12, `rounded-full`.

| Radius | Use |
|---|---|
| 4 | kbd, tooltip, label chip, menu item, scrollbar thumb, segmented inner button |
| 6 | buttons, inputs, selects, list rows, tabs pill, status bar items |
| 8 | cards, panes, menus, popovers, toasts, table frame |
| 12 | dialogs, command palette, drawers/sheets (inner corner only) |
| full | state chips, count badges, dots |

(RA-20: remove other values.)

### 2.6 Elevation

Three levels only. Hierarchy between parts comes from surface steps, not shadows.

| Level | CSS variable | Dark | Light | Use |
|---|---|---|---|---|
| 0 | — | none (borders) | none | everything in flow |
| 1 | `--shadow-1` | `0 8px 24px rgb(0 0 0 / 0.36), inset 0 1px 0 rgb(255 255 255 / 0.04)` | `0 8px 24px rgb(15 17 20 / 0.12), 0 0 0 1px rgb(15 17 20 / 0.04)` | menu, tooltip, toast, select popup, combobox list |
| 2 | `--shadow-2` | `0 24px 64px rgb(0 0 0 / 0.5), inset 0 1px 0 rgb(255 255 255 / 0.05)` | `0 24px 64px rgb(15 17 20 / 0.18)` | dialog, palette, drawer, details sheet |

z-index tokens: `--z-sticky 10`, `--z-sheet 30` (details overlay, sidebar drawer), `--z-toast 40`, `--z-dialog 70`, `--z-popover 75` (menu, above a dialog that opens it), `--z-palette 80`, `--z-tooltip 90`.

### 2.7 Icons

- Library: `lucide-react` only. No second set. No emoji in UI labels.
- Stroke in screen pixels, the same at every size (CSS `vector-effect: non-scaling-stroke` on `.lucide *`, as lucide's `absoluteStrokeWidth`): 1.25px at 12, 14 and 16; 1.5px at 20 and 32. A `strokeWidth` prop does not win over it.
- Action icons are outlined and neutral, never in a state color. State glyphs are filled shapes of their own (4.10), not lucide.
- Sizes (export as constants in `ui/styles.ts`: `ICON = { xs: 12, sm: 14, md: 16, lg: 20, xl: 32 }`):

| Size | Use |
|---|---|
| 12 | chevrons in dense rows, icons inside meta text |
| 14 | default: rows, buttons, menu items, status bar, tabs |
| 16 | icon buttons in title bar and toolbars, dialog close, palette search |
| 20 | sign-in, empty state (small) |
| 32 | empty-state hero |

- Color: `currentColor`. Idle icon-button icon `--muted`, hover `--ink`. Menu item icon `--ink-2`.
- Action icon map (one icon per meaning everywhere): new `Plus`, add repo `FolderPlus`, filter `ListFilter`, search `Search`, toggle sidebar `PanelLeft`, toggle details `PanelRight`, all tasks `ListTodo`, agents `LayoutGrid`, terminal `SquareTerminal`, changes `FileDiff`, history `History`, push `ArrowUpFromLine`, pull request `GitPullRequest`, branch `GitBranch`, copy `Copy`, more `Ellipsis`, settings `Settings`, close `X`, maximize `Maximize2` / restore `Minimize2`, new terminal `SquareSplitHorizontal`, refresh `RefreshCw`, theme `SunMoon`, keyboard `Keyboard`, notifications `Bell` / `BellOff`, account `CircleUser`, pin `Pin` / `PinOff`, blur names `EyeOff` / show names `Eye`, rename `Pencil`, add subtask `ListPlus`, remove workspace and remove project `FolderMinus`, external link `ExternalLink`, wrap `WrapText`.

### 2.8 Motion

| CSS variable | Value | Use |
|---|---|---|
| `--dur-press` | 80ms | pressed bg |
| `--dur-hover` | 120ms | color/bg on hover (current value, keep) |
| `--dur-pop` | 160ms | menu, tooltip, toast in |
| `--dur-modal` | 200ms | dialog, palette, sheet, drawer in |
| `--ease-out` | `cubic-bezier(0.16, 1, 0.3, 1)` | entering |
| `--ease-in` | `cubic-bezier(0.4, 0, 1, 1)` | leaving (70% of enter duration) |
| `--ease-standard` | `cubic-bezier(0.4, 0, 0.2, 1)` | toggles, chevrons |

- What moves: opacity; menus and tooltips +4px slide from the anchor side; dialog and palette scale 0.98 to 1; drawer and sheet slide on X. Never animate panel width while dragging. No bounce.
- Endless motion is built for the 8 frames a second of `lib/motion-ticker.ts`: every duration is a whole number of 125 ms ticks, and keyframes sit on ticks. Details and the designs that were compared: `docs/design-icons.md`.
- Running (`.hm-beat`): a running state glyph holds still and blinks once per 2000ms (opacity and scale on the outer svg; 3 of 16 frames differ). Every running glyph blinks on the same tick. Nothing else in a glyph moves; chips do not pulse.
- Busy spinner (`ui/Spinner.tsx`, `.hm-spin8`): 8 dashes, a bright head and a fading tail, `rotate` with `steps(8)` over 1000ms: one dash per tick.
- Link into a running stage: fills toward the node (`scaleX`, then fades), 2000ms, on the same clock as the blink.
- Sidebar (`.sb-*` in `styles.css`): the current-row bar grows on Y over `--dur-pop`; chevrons turn over `--dur-hover`; an unfolded list slides in 4px over `--dur-modal`; a row added after the first paint slides in (`hm-pop`); a row that starts to need input flashes `--signal-soft` once over 600ms; a state glyph changes color over `--dur-modal`. The first paint does not move.
- Skeleton (`.hm-pulse`): one opacity pulse per list (1 → 0.45 → 1, 2000ms); the bars are still and do not repaint.
- `@media (prefers-reduced-motion: reduce)`: all transitions become opacity only at 80ms; the running glyph is still (its own shape, not a frozen frame); the spinner shows three dots; the stage link is a full line; the skeleton does not pulse; `scroll-behavior: auto`. This is CSS only; no component reads the media query. Every `.sb-*` class is listed there too (a test checks it): unfold is an 80ms fade, the bar and chevrons do not move, no flash.
- Window without focus: `lib/window-focus.ts` sets `data-window="inactive"` on `<html>`, in the app and in a browser tab. Every endless animation stops then and shows the still form of reduced motion (running glyphs, spinners, stage links, skeletons), and the title bar text turns `--muted`. A test checks that each endless animation in `styles.css` is listed. Endless motion animates `transform` or `opacity` only, never `background-position`.
- With focus, `lib/motion-ticker.ts` moves every endless CSS animation 8 times a second (125 ms), all on one clock, so the page draws 8 frames a second however many things move. It does nothing while the page is hidden. Transitions and one-shot animations run as usual.
- Feedback by wait time: under 100ms nothing; 100ms-1s the control is busy (disabled + label kept); 1-3s spinner in the control (a button shows its busy spinner at once on click, see Button states); over 3s a stage label ("Creating worktree...", "Pushing..."). Skeletons appear only after 200ms and stay at least 300ms (no flash, RA-29).

---------------------------------------------------------------------

## 3. Layout

### 3.1 App shell

```
+------------------------------------------------------------------+
| Title bar 36                                                     |
+-----------+------------------------------------+-----------------+
| Sidebar   | Main                               | Details         |
| 320       | view header 44 / workspace hdr 44  | 320             |
| (220-440) | tabs 36                            | (320-560)       |
|           | content                            |                 |
+-----------+------------------------------------+-----------------+
| Status bar 28                                                    |
+------------------------------------------------------------------+
```

Parts are flush (no floating cards): the shell color frames sidebar, title bar and status bar; main is one step lighter. Borders between parts: 1px `--line-strong`.

**Title bar** (new, `features/app/TitleBar.tsx`), 36px, `bg-shell`, bottom border `--line`:
- Left: in Electron on macOS a 76px empty gutter for the traffic lights (`:root[data-shell="electron"][data-platform="mac"]`); on Windows Electron a 140px right gutter for `titleBarOverlay` window controls. In the browser no gutter.
- Left group: sidebar toggle (`PanelLeft`, icon button 28), wordmark "Natamux" 13/600 (hidden < 1024), breadcrumb of the current view: `repo / T-0018 title` (13, ink-2, truncate, max 40%).
- Center: command center button, 28px high, width `clamp(200px, 36vw, 520px)`, `bg-input`, 1px `--control`, radius 6, `Search` 14 + "Search or run a command" muted + `Mod K` kbd at right. Opens the command palette.
- Right group: needs-you pill (hidden when 0): amber chip "3 need you" (`bg-signal-soft`, 1px `--signal-line`, text `--signal`, 12/500, 24px high); click opens the jump palette filtered to needs-you. Then "Start a task" (`Plus`, icon button with tooltip "Start a task  C"), details toggle (`PanelRight`).
- Electron: whole bar is `-webkit-app-region: drag`; every control `no-drag`. Window inactive (`:root[data-window="inactive"]`): title bar text and icons use `--muted`.
- Moves out of the sidebar header: "Natamux" title and the "Start a task" button (the sidebar keeps the filter field and lists).

**Sidebar** (`<nav aria-label="Workspaces">`), `bg-sidebar`, default 320 (the same as the details), min 220, max 440, resizable, collapsible (Mod+B or title bar toggle; dragging below 180 collapses). Structure top to bottom:
1. Filter field 28px (`ListFilter` icon, placeholder "Filter tasks", clear button, `/` kbd hint). 8px gutter.
2. Nav rows (28px): All tasks + count, Agents + count.
3. "Workspaces" header 28px, sticky (`position: sticky; top: 0`), with "Add a project" and "Start a task" icon buttons (24).
4. Scrolling tree of repo groups and workspace rows. 12px bottom padding.
Only part 4 scrolls (fixes NAV-16).

**Main** (`<main id="main">`), `bg-canvas`, `container-type: inline-size; container-name: main`. Min widths: terminal content 480, diff 560, table 360 (card list below 560).

**Details** (`<aside>`), `bg-surface`, default 320 (the same as the sidebar), min 320, max 560, resizable. Modes: docked, overlay sheet, full page (see 3.2). Open/closed remembered per task id in the view store (fixes WS-16). Until the user opens or closes them, the details of a task are open when they dock beside its workspace (the task has a workspace), so its progress is in sight; elsewhere, and as a sheet or a page, they start closed. A list address hides the details without counting as a close. Auto-closed when the Changes tab opens and main would drop below 900 (WS-03/WS-25).

**Status bar** (`features/app/StatusBar.tsx`), 28px, `bg-shell`, top border `--line`, items 24px (see 4.27).

In the native app, the title bar and status bar use the same height: at least 34px for the macOS window controls, growing with the UI font size. The web dashboard keeps the heights above.

**Panes** (terminal grid, agents grid): gap 8, outer padding 8, pane radius 8, 1px `--line-strong`, header 32, min pane 320 x 200. Grid uses `repeat(auto-fill, minmax(320px, 1fr))` unless the user picked a layout.

**Fixed heights**: title bar 36, view header 44, workspace header 44, tab row 36, section header 28, pane header 32, status bar 28, control 28 (dialog 32), list row 28, workspace row 44 (+16 for activity), table row 40.

### 3.2 Responsive rules

Breakpoints (Tailwind v4 defaults kept, plus one): `md` 768, `lg` 1024, `xl` 1280, `2xl` 1440 (set `--breakpoint-2xl: 90rem`). A hook `hooks/useLayoutMode.ts` mirrors them with `matchMedia` and returns `{ sidebar: 'docked' | 'drawer', details: 'docked' | 'sheet' | 'page', coarse: boolean }`. Content that depends on main width (table columns, diff mode, pane grid, header actions) uses container queries `@container main (...)`, not the viewport.

Extra rule at every width: details dock only if main stays >= 640 after docking; otherwise they open as a sheet. So a wide sidebar never crushes main.

| Width | Sidebar | Details | Main content | Title bar | Status bar |
|---|---|---|---|---|---|
| >= 1440 | docked 320 | docked 320 when open | table all columns; diff side by side; agents auto-fill | full | full |
| 1280-1439 | docked 320 | docked if main >= 640, else sheet | table drops Branch | full | full |
| 1024-1279 | docked, default 248, max 30vw | sheet: slides over main from the right, 360, `--shadow-2`, no scrim, stays until Esc / close / toggle | table drops Branch + PR; diff inline if diff width < 720; agents max 2 columns | wordmark hidden | Projects / Import become icon-only with tooltips |
| 768-1023 | drawer: 300 (max 85vw), slides from left over a scrim, opened by the title bar toggle or Mod+B, closes on pick / Esc / scrim click | sheet with scrim, 360 (max 90vw) | table: Id, Task, State, Last activity; diff inline only, file list collapses to a file picker above the diff; terminal panes stack when < 320 each; workspace header actions: Push stays, PR becomes icon+"PR" | breadcrumb shortened to task id | only Live dot, running, needs-you, background jobs (spinner only), `?`, account |
| < 768 (design at 390) | drawer full height, width min(360, 100vw) | full page with a Back button (`ArrowLeft`), replaces main | table becomes a card list; board shows one column at a time with a state segmented control on top; workspace: title wraps to 2 lines, Push/PR go into a "..." menu, tabs scroll, ONE terminal at a time with a pane switcher (Terminal 1 / Terminal 2 chips); agents: 1 column, each pane `min-height: 60vh`, scroll; diff inline + wrap on; dialogs become bottom sheets; toasts full width | 44px: menu, view title, needs-you pill, `+`; command center becomes a `Search` icon button | hidden; Live state is a 6px dot on the title bar menu button; status items move to the drawer footer |

Touch (`@media (pointer: coarse)`, any width): control height 40, list rows 48, workspace row 56, icon hit area 40 (icon size unchanged), resize handles hidden (use settings or drag-free defaults), hover-only controls are always visible (fixes RA-09).

Large screens (>= 1920): no max width; the Task column takes extra space; table text stays 13 (RA-08: the UI size setting covers users who want bigger).

Status bar overflow rule (all widths >= 768): items have a priority. When the bar's `scrollWidth > clientWidth` (ResizeObserver), drop labels of the lowest priority items first (icon + tooltip), then fold them into a "..." menu. The background jobs item can lose its label but never folds. Never wrap to a second line (fixes NAV-19, RA-04, WS-34).

---------------------------------------------------------------------

## 4. Components

Each lived in the web `components/ui/` folder (removed) unless noted. "Keys" lists keyboard behavior beyond Tab.

### 4.1 Button (`styles.ts` `button()` + `ui/Button.tsx`)
- Variants: `primary` (bg ink, text canvas; one per view), `secondary` (bg raised, 1px control border, ink), `ghost` (transparent, ink-2 text, hover bg-hover + ink), `danger` (bg danger, white), `link` (no box, `--link`, underline on hover).
- Sizes: `xs` 24 (pad x 8, icon 12, only inside rows/pane headers), `sm` 28 (default, pad x 10, icon 14), `md` 32 (dialogs, sign-in, empty states; pad x 12, icon 14). Text 13/500. Gap 6. Radius 6.
- States: hover (primary 85% ink; secondary bg-hover + control-hover border), active (bg-active), focus-visible (2px `--focus` ring, offset 1), busy (the 8-dash spinner of `ui/Spinner.tsx` replaces the icon, label stays, width locked with `min-width` from first render), disabled (opacity 0.5). Native app: every button whose click waits for an answer (daemon, agent, git) is busy from the click until the answer, only the clicked one; others the work turns off are just disabled. The one way is `busy` / `busy_icon` in `components/button_style.rs`; a test bans any other spinner on buttons.
- Disabled with a reason: use `aria-disabled="true"` (stays focusable) + tooltip with the reason ("Nothing to push: up to date with origin/<branch>"). Click does nothing. Use `disabled` only when no reason is useful.
- Optional shortcut chip at the end (`Kbd` on-inverted variant for primary, 70% opacity). Never on Cancel.
- Labels: verb first, sentence case, no period, max 3 words when possible.

### 4.2 Icon button (`styles.ts` `iconButton()` + `ui/IconButton.tsx`)
- Square 28 (icon 16) in title bar/toolbars; 24 (icon 14) in rows and pane headers. Radius 6. Idle color muted; hover bg-hover + ink; pressed state for toggles via `aria-pressed` = bg-selected + ink.
- Required props: `label` (sets `aria-label` and tooltip), optional `shortcut`. No `title` attribute.
- Hover-revealed icon buttons (row "...") use `opacity-0` + `group-hover/focus-within:opacity-100`; always visible on coarse pointers and while their menu is open.

### 4.3 Input (`styles.ts` `input`, `ui/SearchField.tsx`)
- Height 28 (32 in dialogs), pad x 10, bg input, 1px control border, radius 6, text 13 ink, placeholder `--placeholder`.
- Hover: control-hover border. Focus: border `--focus` + no box-shadow; the ring is the border plus `outline: 1px solid var(--focus); outline-offset: -1px` on the wrapper via `:focus-within` (one ring, fixes RA-24, WS-26). Inner `<input>` has no outline.
- Invalid: `aria-invalid="true"` -> border danger-text; message below in 12px danger-text with `CircleAlert` 12, linked by `aria-describedby`.
- SearchField: leading icon 14 muted; trailing clear button (`X` 14, icon button 20) when there is a value; `/` kbd hint when empty and not focused. Esc: first press clears the value, second press blurs (fixes NAV-15).
- Textarea: same tokens, pad 8/10, min 3 rows, resize vertical.

### 4.4 Select (`ui/Select.tsx`)
- Native `<select>` (keyboard and screen readers work), drawn like Input. Sizes 28 / 32. Chevron `ChevronDown` 14 muted at right 8. One component for every select in the app, including `TaskEditForm` priority (fixes NAV-10).
- Long or searchable lists (branches, repos with many entries, "add a pane") use `ui/Combobox.tsx` (in-house, ARIA combobox + listbox): input 28/32, popup with `--shadow-1`, rows 28, groups with caps headers ("Recent", "Branches", "Task branches"), type to filter, Up/Down, Enter, Esc. Fixes NAV-28, WS-28.

### 4.5 Checkbox
- Native `<input type="checkbox">` 14px, `accent-color: var(--accent)`, inside a `<label>` row of height 28 with gap 8. Focus ring on the box. No custom drawing.

### 4.6 Segmented control (`ui/Segmented.tsx`)
- For 2-4 exclusive view options (Table/Board, Side by side/Inline, pane layout 1/2/4/Auto).
- Track: bg raised, 1px line, radius 6, pad 2, height 28. Segment: height 22, pad x 8, radius 4, 12/500, icon 14. Selected: bg surface (light) / `#2a2c31` (dark), ink, `0 1px 2px rgb(0 0 0 / 0.2)`. Unselected: muted, hover ink.
- Semantics: `role="radiogroup"` + `aria-label`; segments `role="radio"` `aria-checked`. One tab stop; Left/Right/Home/End move and select.
- Labels are always the option name, never the current state (fixes WS-03). When main < 560, labels hide and segments become icon-only with tooltips.

### 4.7 Tabs (`ui/Tabs.tsx`)
- Row 36, bottom border line. Tab: pad x 10, 13/500, icon 14 + label gap 6, muted; hover ink; selected ink + 2px ink bar at the bottom (inside the row). Optional count badge.
- `role="tablist"`/`tab`/`tabpanel`, `aria-controls`. One tab stop; Left/Right/Home/End move and activate. Number keys 1-4 activate workspace tabs (see 5.1).
- Overflow: horizontal scroll with 16px edge fades; no wrap. Right side of the row holds tab-specific actions (New terminal, layout).
- New terminal takes the lowest free number from 2 that no stage of the task may use (`reserved` of `GET /tasks/<id>/terminals`), so no stage pastes into it or closes it. It also skips the name of a terminal that still closes. It waits for the first terminal list of an unfinished task.
- Terminal limits (T-0438, V1): the daemon holds at most 512 shells in all and 64 for one task (were 64 and 32). The shell past a limit is refused with the same error as before; the app shows it as it did.
- Terminal find (native pane, `Cmd+F`; T-0438, V3): the scan starts 120 ms after the last key, and a new term stops the old scan. It stops at 10,000 matches; then the count reads "N of 10,000+" and, with no current match, "10,000+ found".

### 4.8 List row (generic)
- Height 28, pad x 8, radius 6, gap 6, icon 14, text 13. Trailing meta 12 muted, right-aligned, tabular.
- States: hover bg-hover; selected bg-selected; selected + list focused bg-selection-active; focus-visible inset 2px ring (`outline-offset: -2px`).
- Used by: changed-file rows, menu rows, palette rows (32 there), nav rows.

### 4.9 Tree row: workspace row (`features/sidebar/WorkspaceRow.tsx`)
The height follows what the row needs (`rowTier` in `features/sidebar/sidebar-tree.ts`). Pad 10 left and right, radius 6 (8 for a card), no chevron:
```
attention (needs-input, failed, blocked), min 68px, card tinted with the state color (.row-attn):
[glyph10] Title (13/400, ink, truncate)                [unseen dot] [age 12 muted | ... on hover]
         Which test runner should I use? (12 ink, up to 2 lines)
         [Answer] T-0018 3/5 Review                                [agent]
live (running, review, ready), min 40px:
[glyph10] Title (13/400, ink, truncate)                [unseen dot] [age 12 muted | ... on hover]
         T-0018 3/5 Review [subtasks 1/3] Edit a.ts (ink-2, truncate)  [PR #12] [agent]
quiet (done, cancelled, draft), min 24px:
[glyph10] Title (12/400, ink-2; muted when finished, cancelled line-through)   [age 12 muted]
   |  [glyph8] [agent12] Implement  Edit a.ts …                 T1
   |  [term12] zsh                                              S2
```
- Text column starts at 32px (10 pad + 14 glyph slot + 8 gap); lines 2 and 3 indent 22px from the row's content edge, so they start under the title.
- Glyph (`components/ShapeGlyph.tsx`): the state shapes of 4.10 at 10px in a 14px slot, for every tier, in `--chip-fg`. 10px matches the cap height of 13px Inter; 8px read as a bullet and blurred the small shapes. Tooltip and screen readers get the state label.
- Task glyph: `running` while any row or parallel stage under the task runs, else the task state (`taskGlyphState`).
- Opening a task from anywhere (sidebar, notification, Agents grid, palette) unfolds a folded project, or "N finished" for a finished task; the card takes the tree's tab stop (T-0436). The open does not scroll the tree. Only a notification click, or the task list shown again after a task opened while it was hidden, shows the card: a card all on screen stays, any other card scrolls to the middle of the list (T-0444).
- Only the open workspace shows the rows under it, and the parent of an open subtask. No row opens by itself, and the user cannot fold the open one. A folded row still shows its subtasks in an attention tier (needs-input, failed, blocked) as cards under it (T-0022). The row carries `aria-expanded` when it has work under it. A click, Enter or Right on a folded row opens that task.
- Live line 2: repo chip (pinned rows), task id in mono (tooltip: branch), the step `n/m` (only with 2 steps or more; a parallel group is one step), the current stage (in a group the most urgent stage), subtasks `done/all`, what the agent does (running and folded only; open, the terminal rows say it), pull request number in the checks color (the chip of an open native card adds "· conflicts" in the failed color and "· changes requested" in the needs-input color), the icon of the task's agent (icon only, tooltip: its name; folded and open, since the terminal rows name the agent of each stage). Screen readers hear every step through `aria-describedby` ("Steps: Spec done, Implement needs input, …").
- Attention card: the question (needs-input; "Waiting for your answer" until it is known) or the reason (failed, blocked) on up to 2 lines, then id, step and stage. A needs-input card has an **Answer** button (`Answer T-0018`, not a tab stop) that opens the terminal of the waiting terminal, or the first terminal.
- Under the open row, inside a 1px `--line` guide under the task glyph (`ml-4`): first one row per open terminal in terminal order, then a stand-in row for each parallel stage with no terminal yet, then the subtask rows (full rows, one level only). Terminal rows are 22px (40 on touch), glyph lined up with the title: shape glyph 8 (muted ring with a dot, tooltip "State not known yet", for an agent with no state yet, such as one started by hand that has had no prompt yet; `SquareTerminal` 12 muted for a terminal with no agent), agent icon 12 (tooltip: the agent's label), stage name (a terminal that a stage of an earlier step opened keeps that stage and shows done, or the state its agent's hooks give later) or "Terminal 2" for an agent on no stage or the program (`bash`, `zsh`) for a terminal with no agent, what the agent does (muted, truncate), terminal tag `T1` (11 mono muted, tooltip "Terminal 1"; none when the name already says the terminal). Accessible name: "Implement, Claude Code, Terminal 1, Running"; "Terminal 2, Claude Code, State not known"; "Terminal 2, zsh". They come from `GET /tasks/<id>/terminals` (`terminals`, `lanes`, `programs`), read again when the live feed says a terminal started or ended, its program in front changed, or a hook changed its agent's state (`shells.changed`), and every 5 min as a fallback, for tasks that are running or need input, and the open workspace. A pick opens the task's terminal on that terminal (`requestShell`); a terminal that closed since then gives the first agent terminal, as opening the workspace does.
- A finished or pinned subtask stays where it was (finished list, pinned group). An open subtask of a finished parent stays at the top level, so it is never folded away in "N finished". A subtask whose parent is not shown stays at the top level. A filter that matches a subtask keeps its parent in view, open, with the subtask under it.
- Folds of groups and "N finished" lists are kept per browser in `natamux.sidebar-folds` (only what the user picked; the newest 300). Task rows keep no fold.
- Age moves to line 1 and swaps with the "..." button on hover/focus, so the slug gets the full line 2 (fixes NAV-27 truncation) and nothing overlaps.
- States: hover bg-hover; current (open in main) bg-selected + a 2px `--accent` bar at the left (`.sb-row`); keyboard focus ring inset; selected + focused list bg-selection-active.
- Finished rows: title and meta use `--muted` (no opacity, fixes RA-10/11); cancelled title `line-through` in the finished group only.
- Native sidebar cards keep the same task glyph, title, and age or short reason size and header position when they open. Titles use 13px in live and attention tiers, 12px in the quiet tier; an open title can wrap to two lines. The state glyph stays in its 14px box, and agent icons stay at 12px.
- Unseen change (agent finished or asked since the user last opened it): title weight 600 and a 6px accent dot before the age; the row name ends with ", unseen" (P2). The native app also shows the dot for a background result (T-0390): a turn that background work started, not the user, ended since the task was last opened (`backgroundResultAt`, `view.json` `seenResults`). The Dock counts that task once.
- Rename: F2 or double-click title or menu "Rename". Field replaces the title line only (the row keeps its height and other lines), height 24, all text selected in both paths, Enter saves, Esc cancels, focus returns to the row (fixes NAV-23).
- Row menu (right-click, Shift+F10, ContextMenu): View changes, Rename, Add subtask… (`ListPlus`; only for a task with no parent, in every state; opens the Add subtask dialog), Pin to the top, Copy branch name, Copy folder path, Reveal in Finder (T39: selects the task folder in the file manager, never opens a file; off while the daemon is on another machine or the folder is gone; **Reveal in File Explorer** on Windows, **Open Containing Folder** on Linux), Cancel task (`Ban`, danger; only while the task is not Done or Cancelled; opens the Cancel confirm, which for a task with open subtasks also says "Its subtasks T-0512 and T-0513 keep working.", with no checkbox), Remove workspace, Delete task.
- Group (repo): a card around the header and its rows (radius 10, 1px `--line`, `--surface` 55%; 8px between groups; rows inset 2px, 4px below the last). The card sets `--project` to the project color (see Project colors). Header: 28px band with a gradient from `--project` 16% to transparent at 85% (20% to 4% on hover), chevron 12, `FolderGit2` 14 in `--project`, name 13/600 ink, project count badge (screen readers: "3 workspaces"), hover "+" (24), hover gear "Settings of <project>" (24, opens Project settings), hover blur toggle "Blur names" / "Show names" (24, `EyeOff` / `Eye`, `aria-pressed`, always shown while on), hover "more" menu (24): Start a task, Settings, Rename… (`Pencil`; opens the small dialog "Rename project": a Name field filled with the name and selected, the line "Only the name changes. The folder and existing branches stay.", **Cancel** / **Rename**; Rename is off while the trimmed name is empty, unchanged or over 100 characters; Enter saves with `PATCH /repos/:id`, then the dialog closes and toasts "Renamed to <name>."; on an error it toasts and keeps the text), Blur names / Show names, Move up (not on the first project), Move down (not on the last), separator, Remove finished workspaces (only while the group has some), separator, Remove project (for every project; disabled with the line "Remove its workspaces first" while the project has workspaces; asks first). Right-click, Shift+F10 or ContextMenu on the header opens the same menu. Drag a header onto another header to reorder the projects: the upper half drops before it, the lower half after it, and a 2px accent line on that edge shows where it lands. The ghost shows the name as the header does (hidden while blurred). The new order shows at once and is saved with `PUT /repos/order`; when that fails the old order comes back with an error toast. A project that is gone (only its tasks name it) cannot be moved. Collapsed group with the current or a needs-you workspace inside shows a 6px dot in that state color after the count (NAV-26).
- Blurred project (for screen sharing; per browser, `localStorage` `natamux.blurred-projects`): the card gets `data-blurred`; every `data-private` text in it blurs 5px: project name, task titles, ids, steps, stages, questions, activity, agent row labels and terminal tags, also in subtasks, finished rows and the project's pinned rows. Glyphs, ages, counts and pull request numbers stay sharp. Blurred text has no tooltip, and labels that show as tooltips say "this project" instead of the name. The rename field stays readable. The desktop app draws each private text as a picture of the text with the same 5 px blur, in the text's colour and place (tooltips show bullets). The picture is made in the background: until it is there, and when it fails, a soft bar as wide as the text shows. The sharp text never shows.
- "N finished" disclosure: 24px row, 12 muted, chevron 12, indent 32. In the desktop app the hover background and focus ring cover the whole row, its button too. Hover `FolderMinus` button (24) "Remove finished workspaces in <project>": asks first, listing the task ids; reads the files that are not committed first, names each workspace that has some ("T-0002 (3 files)") with **Remove anyway**, removes the workspaces one after the other, and ends with one toast. Once read, the text also ends with "Files that git ignores go too: T-0002 (.env, dev.sqlite) and 3 more." (five names over all tasks; "Could not check T-0003 for files that git ignores." when the read failed); the buttons do not wait for it. It takes exactly the rows of the fold: pinned workspaces and the ones the sidebar filter hides are not part of it.
- No projects: one 12 muted line "No projects yet" and an "Add project" text button that opens the projects panel. "Add task" is off with "Add a project first"; "Start a task" opens the projects panel with the toast "Add a project first."
- Pinned group: caps header "Pinned" + count; pinned rows show the repo name as a prefix chip on line 2 (NAV-25).
- Keys (roving tabindex, one tab stop for the whole tree, fixes NAV-17, RA-23): Up/Down move, Home/End, Right expands a group, opens a folded task / moves to first child, Left collapses a group / moves to parent (the open task does not fold), Enter opens, F2 renames, Shift+F10 or ContextMenu opens the row menu, Delete asks to remove the workspace, type-ahead by title.

### 4.10 Status glyphs (`components/ShapeGlyph.tsx`, `components/StatusGlyph.tsx`)
One family of filled shapes for every place: the table, palette, pane tabs and terminal header (`StatusGlyph`: 10px shape in a 16px box), the sidebar (10px; terminal rows 8px) and the stage markers. Color `--chip-fg` of the state. Every state has its own silhouette, so color is never the only cue (fixes WS-33, WS-35). Each art size is drawn on whole pixels (`ShapeSvg`, viewBox = size + padding). Hollow means not started, full means alive, half means running but quiet.

| State | Shape | Motion | Label (sr-only + tooltip) |
|---|---|---|---|
| draft | dashed ring (4 dashes) | — | Draft |
| ready | ring | — | Ready |
| running | full disk | blinks once per 2000ms (`.hm-beat`) | Running |
| running but quiet | ring, lower half filled, needs-input color | — | Running, but quiet |
| idle | speech bubble (wide body, tail at lower left) | — | Idle |
| needs-input | diamond | — | Needs input |
| review | rounded square | — | In review |
| blocked | two bars | — | Blocked |
| failed | triangle | — | Failed |
| done | check | — | Done |
| cancelled | dash | — | Cancelled |
| state not known yet | ring with a dot, muted | — | State not known yet |

Stage markers (`features/stages/StageMarker.tsx`) use the same shapes: done is a green disk with the check; the current stage is a disk in `--chip-bg` with a 2px ring in `--chip-fg` and the state shape inside (only running blinks); upcoming is a muted ring; skipped is a muted dashed ring with the dash. Inner shapes are an even number of pixels.

Dots (`.state-dot`, 8px) stay for chips, filters and board headers. Draft dot = 1.5px ring.

### 4.11 Chips and badges
- State chip (`.state-chip`): 20px high, pad x 8, radius full, 12/500, 6px dot, `--chip-bg` / `--chip-fg`. No pulse animation.
- Count badge: min-width 16, height 16, pad x 5, radius full, 11/600 tabular, bg badge, ink-2. Signal variant (needs-you): bg signal-soft, text signal, 1px signal-line. Accent variant: bg `--accent` 16%, text link (accent text is under 4.5:1 on it in light). Project variant (project headers): bg `--project` 10%, text `--project`.
- Task label chip (native app, `components/chips.rs`): 18px high, max width 112 then ellipsis, pad left 5 and right 6, radius 5, palette `bg` fill and 1px palette `border` line, the Lucide tag icon (12px, `fg` at 75%, 4px before the name), name 12px regular weight in `fg`, no dot. Every place that shows a label uses this chip: sidebar cards, task table, label picker (chips with ×, 20px high, 200px max, picked chip ringed in `fg`; type-ahead rows), label filter menu and active filter chip, task details, GitHub issue import. Colours come from the 13-set palette in `components/label_colors.rs` (light and dark `bg`, `fg`); this is the only hard-coded colour table, kept in one file so a set can be checked for 4.5:1 contrast. Colour rule: user override, then named default (`implement`, `review`), then FNV-1a hash of the normalised name mod 13. `tries-*` labels use `element_background` and `text_muted` and read "Tries of T-0002". Overflow in one-line places: chips in stored order while they fit, the rest as a `+N` chip (18px, radius 5, 12px muted text, 1px border, no fill, tooltip lists hidden names); if one chip plus `+N` does not fit, only `+N`. A blurred project shows an empty 18 x 18 square, radius 5, with the label fill and line.
- Label chip (task labels, relation "part of T-0014", "waits for T-0009"): 20px, pad x 6, radius 4, 12/400, 1px line, ink-2.
- Kbd (`ui/Kbd.tsx`): height 18, min-width 18, pad x 4, radius 4, 11/500 mono, bg raised, 1px line, `box-shadow: inset 0 -1px 0 var(--line-strong)`, muted text. Renders platform keys: macOS glyphs joined (`⌘K`, `⇧⌘P`), Windows words with `+` (`Ctrl+K`). Source: `lib/keys.ts` `formatShortcut('Mod+K')`.

### 4.12 Needs you (`features/app/NeedsYouAnnouncer.tsx`)
- No sidebar section since T-0022. The tree's attention cards (4.9) name each waiting workspace once, with the question; a strip above the tree said it a second time and took up to 40% of the height.
- Signals that stay: title bar pill (3.1), status bar / drawer footer count, document title "(N) Natamux", notifications, the palettes' Needs you group and scope (4.17).
- The pill opens the jump palette scoped to needs-you. With that scope it lists tasks without a workspace too, because the pill counts them.
- A polite live region (`role="status"`, sr-only), outside the sidebar, says "<title> needs you" when a task starts to wait. The tasks that wait when the page opens are not said.
- Native app (T-0390): a turn that background work started (a subagent or background shell that ended, a cron that fired) rings "New background result at <stage>" only with Settings → General → Notifications → "Notify when a background result arrives" on (off by default). Such a turn end does not ring "Finished its turn" either, so a loop does not ring every few minutes. "Flag background work older than" (Off, 30 min, 1 h, 2 h, 4 h; Off by default) lists a running task that waits for background work in Needs you once it has had no update for that long; its sidebar row says "Waiting for Bash: pnpm test since 09:05" and its details banner "Background work with no sign of life for 2h. It may hang."
- Native app: an open pull request with failing checks, a conflict (GitHub says CONFLICTING; no answer yet is no conflict) or requested changes puts its task in Needs you while no agent is at work on it: state idle, in review or done, ready at a release stage, or ready in a task with no agent. The row says "Checks fail", "Conflicts" or "Changes requested" in place of the age, in the needs-input colour; the count, the palettes, the menu bar item, the dot of a folded project and the board's left edge follow. It stays while the problem stands, but rings once per commit: "Pull request #12: checks fail, conflicts". A task that rings for itself at that moment does not ring twice.
- Native app (T-0304): a stage whose agent ends its turn with a report, not a question and not `natamux done`, also rings: "Finished its turn at <stage>". It stays idle, so it is not needs-you (no red), but the Dock counts it while it is unseen (the sidebar's unseen dot, `view.json` `seen`): opening the task reads it. A turn that ends on a question, or a `natamux ask`, stays needs input until the user answers.
- Native app: a subtask that becomes done does not ring while its parent's agent is live (the parent has an agent and is running, idle or needs input): that agent is told. Needs input, review, failed and "Finished its turn" ring as for any task, and the Dock count does not change.
- Native app: each ring also runs the user's own command (4.34), with one JSON line on stdin: `task`, `state`, `stage` (or null), `reason` (the first line of the note). It runs with "Notify me" off and with the window in front too, and not in Strict mode. "Notify when a background result arrives" filters it as it filters the notes.

### 4.13 Menu (`ui/Menu.tsx`)
- Popup: min-width 200, max 320, pad 4, radius 8, bg popover, 1px line-strong, `--shadow-1`, z popover.
- Item: 28px, pad x 8, radius 4, 13/400, icon 14 ink-2, gap 8; shortcut at right 12 muted (Kbd text, no box); submenu chevron 12; check mark 14 for toggles.
- Groups: `type: 'separator'` (1px line, margin 4 0) and `type: 'label'` (caps, 24px). Destructive items go last, after a separator, `--danger-text` (NAV-13).
- Position: below the trigger, right edges aligned, 4px gap; flips above if it would overflow; never covers its trigger.
- Keys: opens with Enter/Space/Down (focus first item), Up opens focus last; Up/Down/Home/End; type-ahead; Enter/Space activates; Right opens submenu, Left closes it; Esc closes and returns focus; Tab closes and moves on.
- Context menu: same component at the pointer, opened by right-click on rows and by Shift+F10 / ContextMenu key on the focused row.
- Native app (T-0430, Slack-like): rows 30 high and full width, icon 16 + gap 10, keys at the right edge; the row under the pointer or picked by a key fills with `text_accent` and its text, icon and keys turn `elevated_surface_background`. Lines between groups run edge to edge. Every row starts with an icon; a pick row (one choice of a list) shows its icon first and the check mark at the end. Values: plan-mit-license.md 6.7.2.

### 4.14 Dialog (`ui/Dialog.tsx`)
- Sizes: `sm` 400, `md` 520, `lg` 640. Max height 80vh, body scrolls. Top 14vh.
- `xl` 1120 is a screen of its own (Project settings): height 88vh, top 6vh, body fills the rest and scrolls. Below 768 it takes the whole screen (100dvh, no radius).
- Panel: radius 12, bg popover, 1px line-strong, `--shadow-2`. Scrim `--scrim` (no blur), covers everything except the toast layer.
- Header pad 20 20 8: title 15/600, optional description 13 muted. Close icon button 28 (icon 16) at top right (NAV-29: was 28 with 12 icon).
- Body pad 12 20, fields stack gap 16, label 12/500 ink-2 above the control, helper 12 muted below.
- Footer pad 12 20, border-top line, right-aligned: Cancel (ghost) then primary (with `Mod Enter` kbd). Mod+Enter submits from any field.
- Focus: first field or `[data-autofocus]`; destructive confirms focus Cancel. Tab is trapped (wraps); everything outside gets `inert` (set on `#root` while open; the dialog portals to `body`). Esc closes unless busy. Focus returns to the opener (fixes NAV-01, RA-25).
- Submitting closes the dialog at once when the work can continue in the background; a toast or progress row reports the result.
- < 768: bottom sheet, full width, radius 12 12 0 0, max height 90vh, slides up.

### 4.15 Toast (`ui/Toaster.tsx`, `lib/toasts.ts`)
- Bottom-right, 16px from the right edge, 12px above the status bar (40px from bottom), z toast. Width 360 (max `100vw - 32`). Max 3 visible; older ones collapse.
- Box: pad 12 12 12 14, radius 8, bg popover, 1px line-strong, `--shadow-1`, gap 10. Icon 16 top-aligned (success add, error danger-text, info accent). Text 13 ink; optional detail 12 ink-2.
- Optional actions: `{ label, run }[]` as link-style buttons under the text ("Open", "Undo", "Show details").
- Timing: info/success 5s; error with an action stays until dismissed; error without action 10s. Timer pauses on hover and focus-within. Dismiss icon button 24.
- `role="status"` (info) / `role="alert"` (error) on each item, inside a polite live region (already partly done; keep).
- Use for confirmations ("Committed 3 files", "T-0019 is ready" + Open). Persistent problems stay inline in their view.
- < 768: full width at the bottom with 8px margins.

### 4.16 Tooltip (`ui/Tooltip.tsx`, new)
- One global tooltip layer mounted once in the Dashboard. Triggers opt in with attributes: `data-tip="Close terminal"`, optional `data-tip-kbd="Mod+W"`, optional `data-tip-side="bottom"`. `IconButton` sets them from its props. Text that may be truncated gets `data-tip-overflow` and shows its full text only when `scrollWidth > clientWidth` (fixes RA-32, WS-27).
- Shows after 400ms hover, or at once on keyboard focus (`:focus-visible`). Once one is visible, moving to another trigger within 600ms shows the next at once. Hides on pointer leave, blur, Esc, scroll, pointer down.
- Box: bg tooltip-bg, text tooltip-fg 12/16, pad 4 8, radius 4, max-width 280, `--shadow-1`, 6px from the trigger, flips to stay in the viewport. Content: label, then Kbd chips.
- `role="tooltip"`; the trigger gets `aria-describedby` only when the tooltip adds something beyond its `aria-label` (shortcut, full text).
- Rules: tooltips name icon-only controls and show shortcuts; they never hold the only copy of important info. All `title=` attributes in the app are replaced (grep `title=` under `components/`).

### 4.17 Command palette (Mod+K) and jump palette (Mod+J) (`features/palette/CommandPalette.tsx`, `lib/commands/`)
Shared shell:
- Width 640 (max `100vw - 32`), top 12vh, radius 12, bg popover, 1px line-strong, `--shadow-2`, scrim `rgb(0 0 0 / 0.24)` dark / `rgb(15 17 20 / 0.12)` light. < 768: full width sheet from the top.
- Input row 44: `Search` 16 muted, input 15px, right: scope chip, "Needs you" (signal colors) or a project name (line, raised, ink-2; max width 160, truncated), removable with its X or Backspace on empty input.
- List: max height `min(440px, 60vh)`, rows 32 (one line) or 44 (two lines: title + 12 muted id/branch/repo), radius 6, inset 6. Group headers caps 24px. Matched characters in ink 600 + accent underline-free. Selected row: bg selection-active + `inset 0 0 0 1px color-mix(in srgb, var(--accent) 40%, transparent)` (visible on white too). Right side: Kbd for commands, state glyph + age for tasks.
- Footer 28: hints in 12 muted: `↑↓ move`, `↵ open`, `⇧↵ add to Agents`, `⌥1-9 jump`, `Esc close`.
- Keys: Up/Down (wraps), PageUp/PageDown, Enter, Shift+Enter, Alt+1..9 picks row N (Cmd/Ctrl+digits belong to the browser), Tab cycles scope chips (none → Needs you → each project that has a task, in project order → none), Esc closes and restores focus. Order is frozen while open (live updates do not move rows).
- Mod+K (everything): empty query shows "Needs you" (max 5), "Recent" (workspaces opened, max 5), "Suggested" commands. Typing searches commands (with category prefix: "Task:", "Workspace:", "View:", "Theme:", "Project:"), tasks (id, title, branch), workspaces and projects. `>` prefix = commands only; `#` prefix = tasks by id. No match: rows "Add task “query”" and "Start task “query”". A project scope keeps only that project's tasks and hides Recent and Suggested; its empty state is "No workspace in <project>."
- Mod+J (jump): only workspaces and their terminals (Terminal 1 agent, Terminal 2...). Empty query: needs-you first (needs-input > review > failed > blocked), then running, then recent. Enter opens the workspace on that terminal; Shift+Enter adds it to the Agents grid.
- `lib/commands/` is the single registry: `{ id, title, category, shortcut?, when?(ctx), run(ctx) }`. The palette, menus (shortcut column), tooltips and the shortcut sheet all read it, so a shortcut is defined once.

### 4.18 Shortcut sheet (`?`) (`features/app/ShortcutSheet.tsx`)
- Dialog `lg`, title "Keyboard shortcuts", search field, groups from section 5.1, two columns >= 1024. Opened by `?` and the status bar `Keyboard` button. Replaces the status bar hint text (NAV-19).

### 4.19 Empty state (`ui/EmptyState.tsx`)
- Centered in its container, max width 360, gap 8. Icon 32 muted (stroke 1.5) in a 56px circle bg raised; title 15/600; body 13 muted (1-2 sentences); one primary action (`md`) + optional link; optional Kbd hint.
- Variants with exact copy:
  - Welcome (no tasks, desktop app): shows in the All tasks main area when the daemon is loaded and there are zero tasks. It goes away with the first task and is not saved anywhere.
    - Centred column, max width 700, scrolls in a short window. Header centred: the Natamux mark 40px (`assets/icons/natamux-mark.svg`, a copy of `site/public/icon.svg`), title **Welcome to Natamux**, muted line "Run coding agents side by side. Three steps to start.". Then the three steps in one settings card (surface background, `border_variant` border, radius 8, separators at the tile inset), then [Add task `N`] [Start a task `C`] centred under the card.
    - A step row has 12px padding, a 24px circle with its number (a check in the success colour when done), a medium title and a muted body. Its action sits at the right of the text; when the row is too narrow (text under 280px) the action wraps under the text, lined up with it.
    - Step 1 **Choose a project**: "Pick the folder of a git repository. Each task works in its own worktree of it." With a project: "<name> is ready." or "<name> and N more are ready." and the check. [Choose folder…] opens the folder picker and adds the pick at once (toast "Added <name>." or the daemon's reason as an error). Disabled while it adds. Link **Type a path…** opens the Projects dialog.
    - Step 2 **Sign in to your agents**: "Natamux runs your agents in its terminals. Open any terminal, start the agent you use and sign in once, as it asks. Supported agents:". Then a wrapping row of chips, one per agent with hooks (Claude Code, Codex, Gemini CLI, GitHub Copilot, Cursor, OpenCode, Qwen Code, Factory Droid): 24px high, pill, `border_variant` border, editor background, logo 16 (light variant in a light theme) + name 12. Chips are not buttons. Under them the accent link **How to sign in to each agent** with an up-right arrow opens `https://natamux.dev/docs/agents/` in the browser. No action at the right, no done state.
    - Step 3 **Set up your workflow**: "Each task moves through stages, such as Spec, Plan, Implement and Review. Choose the stages and the agent of each one." [Open workflow settings] opens the first project's Stages tab. With no project it is disabled, tooltip "Add a project first".
  - Filter miss: `No tasks match “zzzz”` / "Check the spelling or clear the filter." / [Clear filter]. Sidebar group under a filter: "No matches in natamux (8 hidden)" (fixes NAV-15, WS-24, RA-30).
  - No changes: "No changes" / "The workspace matches its last commit."
  - No agents: "No agent is working" / "Start an agent on a task, or add a pane." / [Add a pane].
  - Error: icon `CircleAlert` danger-text, title "Could not load tasks", friendly sentence, [Retry], "Show details" disclosure with the raw message in mono 12 (NAV-18 pattern).

### 4.20 Loading skeleton (`ui/Skeleton.tsx`)
- Bars radius 4, bg skeleton, heights 10 (meta) / 12 (title), widths from a fixed list (60%, 40%, 75%...) so it does not look random each render. The list pulses its opacity once per 2000ms (`.hm-pulse`); a bar that stands alone pulses by itself. Still with reduced motion and in a window without focus.
- Same row heights as the real content: table 8 rows of 40, sidebar 5 rows of 44, details 3 sections, changes list 6 rows of 28, history 8 rows. Monaco and terminal loading use a skeleton block, not "Loading the viewer." text.
- 200ms delay, 300ms minimum.

### 4.21 Scrollbar
- `* { scrollbar-width: thin; scrollbar-color: var(--scroll) transparent }`, hover `--scroll-hover` (keep). WebKit (Electron): 8px, thumb radius 4 with 2px transparent border, no track.
- Scroll containers with content above the fold get a "scrolled" hairline: the sticky header shows a bottom `--line-strong` border only when `scrollTop > 0` (`data-scrolled`).
- Horizontal overflow (table, filter chips, tabs, board) shows 16px edge fades in the container's background color.
- Terminal: xterm scrollbar visible on pane hover, 8px, same tokens, no border line beside it (WS-30).

### 4.22 Resize handle (`ui/ResizeHandle.tsx`)
- Hit area 8 (`-mx-1`), visual 1px line-strong. Hover after 150ms: 2px accent at 60%. Dragging / focused: 2px accent. Cursor `col-resize`.
- `role="separator"`, `aria-valuenow/min/max`, `aria-valuetext="288 pixels"`.
- Keys: Left/Right 16px, Shift+arrow 64px, Home = min, End = max, Enter = reset to default. Double-click resets (fixes NAV-27).
- Sidebar: dragging below 180 collapses it; the collapsed state shows the title bar toggle as pressed=false.
- Hidden on coarse pointers.

### 4.23 Terminal pane header (`features/terminals/TerminalPane.tsx`)
- Height 32 fixed (fixes the 29/30px mismatch, WS-12), pad 0 4 0 10, bg surface, border-bottom line.
- Left: status glyph 16 (agent panes) or `SquareTerminal` 14 (terminals); terminal name 12/500 ink, or in Agents: `T-0018` mono muted + task title 12/400 as a link-style button with pointer cursor, underline on hover, tooltip "Open workspace T-0018" (WS-20); agent badge only when an agent runs in it, naming the agent the daemon found there, not the task's (WS-13); state text 12 muted truncate; an agent on no stage (started by hand in an extra terminal) shows the state its own hooks gave, or none ("Running · Edit notes/T-0018.md", WS-21).
- A narrow header never moves its buttons out of the pane: the Agents task title gives room first, then the state text and the hint, then the terminal name or the task id; each is cut with "…". The glyph, the agent badge and the buttons keep their size. The state text shows its full text in a tooltip (T-0452).
- Right: icon buttons 24: Maximize/Restore (`Mod+Shift+Enter`), Open workspace (agents grid only), Close. Close tooltip: "Close terminal (ends the process)" and confirms when a foreground process other than the shell is running.
- Maximize in a workspace is a mode of the task (native app, T-0287): the task shows one terminal at a time, full size, whichever terminal the user switches to, until Restore. It is kept per task across tasks and restarts (`view.json`, `maximized`), with the terminal it showed last (`terminals`): the task opens on that terminal again, unless a sidebar row, Answer or a notification names another. In the Agents grid, maximize stays with one pane.
- Focus: the focused pane gets `outline: 1px solid var(--focus); outline-offset: -1px` on the pane frame; header title ink, other headers muted.
- Opening another task's workspace on its Terminal tab puts the keyboard in the terminal a sidebar row, Answer or a notification names, else the one a maximized task showed last, else its first agent terminal (the lowest-numbered terminal that runs an agent), else Terminal 1, once the terminals are read. A name the task no longer has is skipped. Not on a phone, not when opened from an address, and a terminal picked in the jump palette wins.
- Hint after the state text (Agents grid, and Terminal 1 of a workspace while it has no agent): another agent terminal of the task. "Terminal 2 needs input" and "Terminal 2 failed" in signal; "Terminal 5 is working" (Terminal 1 has no agent, such as during an `ownShell` Spec) in muted, as it does not need the user.
- Needs-input pane: one mark only, the state text "Needs input" in signal. No top bar and no header tint (WS-21, T-0015).
- In a workspace the mark shows only while two or more agent panes are on the screen, so it says which one waits. With one agent pane (also when one is maximized, and on a phone) the pane shows no state text for needs-input: the header chip and the stage card in the details (a banner under the header on a phone) say it. The Agents grid has no banner, so its panes always show the mark.
- Body: bg terminal, pad 8 top and bottom, 10 left, 2 right (xterm keeps 8 for its scrollbar, so text has 10 on both sides). 13px, line height 1 (xterm multiplies the font's own height: about 17px rows, as in Ghostty and VS Code), bold 700 in its own color (not bright), block cursor, outline cursor when unfocused, Alt + wheel scrolls 5×. "Jump to latest" pill (24px, radius full, bg popover, `--shadow-1`, `ArrowDown` 14) bottom-right when scrolled up (WS-30). Connection states ("Connecting", "Reconnecting", "The terminal could not start: " with the reason + [Start a new terminal]) as a 28px strip at the top of the body; a reason that does not fit ends with "…" and its tooltip has the whole text, the button is never cut. In the native app the button starts the new terminal in the same pane, under the same name; "Connecting" and "Reconnecting" lead with the 12px `Spinner`, which fades in after 200 ms (`.hm-late-in`), so a quick connect shows none. A terminal that comes back after a restart (`restoring` of `GET /tasks/<id>/terminals`) is covered by an overlay over the whole body (bg terminal, centered `Spinner` 16 and "Restoring GitHub Copilot…" or "Restoring terminal…", 12px muted, `role="status"`) until it leaves `restoring`; the overlay fades out in 150 ms and never changes the terminal's size. "Reconnecting" shows while a dropped connection comes back by itself; it has no button, the screen stays as it was, and the output missed meanwhile follows. If the terminal is gone by then (a daemon restart), the pane shows the ended state below. A pane that comes back (another tab, another task) shows the same screen and scroll position at once, with no strip; "Connecting" shows only for a new connection. While a new connection writes the terminal's history, the screen stays hidden and the body shows the pane's skeleton; the final screen then shows at once, scrolled to the bottom, so no history scrolls by. An ended terminal dims the screen (opacity 60%), hides the cursor and takes no input; a 32px bar at the bottom (bg surface, border-top) shows the task state glyph (done, cancelled) or `SquareTerminal`, "The terminal ended." (with the exit code when it is not 0 and the task is not finished; the finished banner says how the task ended), and [Open a new terminal].
- File paths in the output (native app): with Cmd held (Ctrl on Windows and Linux) the path under the pointer looks as a web link does (hand pointer, `link_text_hover`, 1 px underline, a tooltip with the text), and a click opens it in the task's editor tab, on its line and column. Only `path`, `path:line` and `path:line:column` on one row, with a slash or a line number, and only when the path from the root of the worktree is in the file list of Go to File. Any other path gets no mark and no message. The list is read on the first such hover when it is not kept yet; the underline comes with the answer. The mark goes with the key, and also when the terminal loses the focus.
- With two or more panes, the panes without the focus are not dimmed. Only the focused pane shows the focus outline.
- Dropped files (native app): a drop of files from the system's file manager on a pane types their full paths, quoted when needed, and focuses it. A dragged macOS screenshot thumbnail (a file under `TemporaryItems/NSIRD_*`, up to 20 MB) is copied to `data/tasks/<task>.drops/` inside the drop, and the path of the copy is typed, because macOS deletes the original. The **Start a task** dialog reads such a file at the drop.

### 4.24 Diff view chrome (`features/git/ChangesPanel.tsx`, `ChangedFiles.tsx`, `DiffToolbar.tsx`, `MonacoDiff.tsx`, `ImageDiff.tsx`)
- Layout (main >= 720): left file panel resizable (default 260, min 200, max 420) | right diff column. Below 720: file picker (Select) above the diff, full width, in the order of the file panel.
- Scope switch (native app): a 36 px bar on top of the file panel (in the details panel, in main's left panel, and over the picker when main is narrow), with a text-only segmented control [Uncommitted | Whole branch]. It is always drawn, also over the skeleton, the read error and the empty state. Uncommitted (the start of every task) compares the working tree with the last commit; Whole branch with the merge base of the branch and its base (the parent's branch for a subtask, else the default branch), untracked files included. Kept per task while the app runs. The rail's badge always counts the uncommitted files. Tab and Shift+Tab move between the switch and the file list, and from anywhere else in the tab, as the diff, Tab goes to the switch and Shift+Tab to the file list. A click focuses it, and Left and Right change the scope. With the focus it has a 2px `border_focused` ring.
  - Whole branch has no commit box, no Rollback (header, picker, row menu; `Mod+Alt+Z` shows the Info toast "Rollback works in Uncommitted only.") and no revert arrow. Old-side comments do not show, and one on a removed line gives the Info toast "Comments on removed lines work in Uncommitted only.". New-side comments work as in Uncommitted.
  - `Commit…` from outside goes back to Uncommitted first. A click on a comment moves the switch when only the other scope can show its line, also one in the list of Docs. The Comments list shows under "No changes" too, as a draft can be on a file that is committed.
  - Empty: "No changes", with "The workspace matches its last commit." or "The branch has no changes of its own.". More than one merge base, or none: the error of the read says so, in place of the files. When the list was read before, the files stay, and the error is a line under the switch (12 px, error colour) until a read works again.
- File panel (`ChangedFiles`): header 32 ("4 changed files" 12/500 muted, then `+340 −88` mono 12 summed over the files with counts; right: in tree view "Collapse all folders" / "Expand all folders", the "View as tree" toggle (aria-pressed, remembered in `natamux.changes-view`), "Rollback…" (Undo2), Refresh). Below it, one `role="tree"` with rows of `--row-h`.
  - List view: status colour on the file name, folder 12 muted truncated at the start, `+12 −3` when the panel is at least 15rem wide, status letter in a 16px mono box with tooltip.
  - Tree view: folders first, natural sort, single-child folders compacted ("web/src"), 12px indent a level, indent guides on hover or focus, chevrons on folders. A collapsed folder shows its summed counts. Collapsed folders are kept per task while the page is open. Picking a file (click, `[` `]`, a review comment) opens its folders once; every folder can fold, the picked file's too, and a fold that hides the cursor row moves the cursor to the folder that hides it (T-0429). Arrow keys, Home, End and type-ahead work as in VS Code.
  - Viewed marks (native app): a row shows a 12px muted check for a viewed file, or an accent dot with the tooltip "Changed since viewed", before the counts. Once a file of the list is viewed, the header says "9 of 14 viewed" in place of "14 changed files"; the narrow picker adds "· Viewed" or "· Changed since viewed" after the path. Only the shown file can be marked: the toolbar's check or `Shift+V`. A mark stands for the content the diff showed, so it is the same in both scopes and a commit keeps it. The daemon keeps the marks per task.
  - Per-file counts come from `git diff --numstat`, and a line count for untracked text files. Binary files, files that are too big, and untracked files after the first 300 have no counts.
  - Copy (native app, T-0350): the row menu starts with **Copy Path** (the full path in the task folder) and **Copy Relative Path**, then **Reveal in Finder**, as in the Files tab (4.33), then a separator.
  - Rollback: the row menu (right click, Shift+F10, ContextMenu key) has "Rollback…" for a file, or for every file under a folder; disabled with the hint "Resolve the conflict first" when only conflicts are left. `RollbackDialog` (md): title "Roll back changes", an "All files" checkbox (indeterminate when some), one row per file (checkbox named "<path>, <status label>", file icon, path, status letter), conflicts unchecked and disabled. Danger text "N new files will be deleted." for A, U and R files. Footer: ghost Cancel (focused) and danger "Roll back N files", off with "Check a file first" or "Another git action is running". The success toast has Undo.
  - Commit box docked at the bottom of the panel: textarea (3 rows, placeholder "Commit message"), then a row: ghost `Generate` (Sparkles icon, tooltip "Draft a message with <agent>", or "Draft a message with an installed agent" when the task's agent cannot answer once, `Mod+Shift+G`) and primary `Commit all` filling the rest with `Mod Enter` kbd. While `Generate` runs it is busy and `Commit all` is off with the reason "Drafting the message…". The draft replaces the text only when the user did not type meanwhile. `Commit…` in the header drafts when the box is empty.
- Diff toolbar (`DiffToolbar`, min 36, wraps):
  - Left: the path (mono 12, folder muted / name ink; a rename shows `old → new`, tooltip "Renamed from x to y"), Copy path, badge "New file · N lines" / "Deleted · N lines".
  - Right: `+12 −3` (text diffs); change navigator (Previous change `Shift+F7` or `Shift+Alt+F5`, "2 of 7" or "7 changes", Next change `F7` or `Alt+F5`, tooltips with key chips; at the last change, Next shows the Info toast "Last change in this file. Press again for the next file." and the next press in the same direction picks the next file of the panel with the cursor on its first change; Previous at the first change does the same ("First change in this file. Press again for the previous file.", last change of the previous file); the hint is dropped by a cursor move, another file or a step the other way; a file with no change to step through (whole new or deleted file, image, binary, notice) goes on at once; with no file in that direction the changes wrap, T-0448); Segmented [Side by side | Inline] (icons only under 960; [Side by side | Stacked] for images); Collapse unchanged lines (aria-pressed); Wrap long lines (aria-pressed); Show image preview (SVG only); Mark as viewed (check, `Shift+V`, aria-pressed); Diff options menu (Ignore leading and trailing whitespace, Show moved code); prev/next file (`[` `]`, in the order of the file panel).
- Remembered per browser: `natamux.diff-side-by-side` (on), `natamux.diff-collapse-unchanged` (on), `natamux.diff-ignore-whitespace` (on), `natamux.diff-show-moves` (off), `natamux.diff-wrap-prose` (on), `natamux.diff-wrap-code` (off).
- Side by side is offered only when the diff column >= 720. Below it the control shows Inline selected and Side by side disabled with tooltip "Needs a wider window" (WS-03). The stored choice is kept and comes back on a wider window. Monaco's own switch (`useInlineViewWhenSpaceIsLimited`) is off, so only one rule decides.
- Monaco fills the remaining height (`flex-1 min-h-0`, no `70vh`, WS-15). Options: theme from the app theme (not `prefers-color-scheme`, root cause of the white editor WS-01), `fontFamily` = `TERMINAL_FONT` (JetBrains Mono, as the terminal; `remeasureFonts()` once it loads), `fontSize` 12, `lineHeight` 18, `lightbulb` off, `glyphMargin: false`, `diffAlgorithm: 'advanced'`, `renderOverviewRuler: true` (green and red marks), `hideUnchangedRegions` (context 3, reveal 20) from the toggle, sticky scroll, `wordWrap` from the toggle (prose files wrap by default, WS-04), `scrollbar: { verticalScrollbarSize: 8, horizontalScrollbarSize: 8 }`.
- Monaco code (`features/files/monaco-setup.ts`): the editor API, the parts these views use (cursor and word moves, diff actions with F7, find, folding, sticky scroll, context menu) and the colors of the languages in `features/files/language.ts`; no language services, so only the editor worker. JSON gets colors only. The dashboard loads the diff code when the page is idle (`prefetchWhenIdle`).
- The editor is built again only for a new file or a new UI size. Every other option, and new text from a refresh (after `workspace.dirty`, or the 60 s fallback), updates it in place, so the scroll position stays.
- New or deleted files are not diffs: show a read-only single editor with the whole file decorated as added (or removed), and no phantom empty line (WS-02). An empty one shows "Empty file."
- Notices instead of an editor: "Renamed without changes.", "The text did not change. Only the file mode may differ.", binary, larger than 1 MB. Above the editor, when the diff finds nothing: "Only whitespace or line endings changed." with [Show whitespace].
- Images (png, jpg, gif, webp, and svg on demand): Before (last commit; "start of the branch" in Whole branch) and After (working tree), side by side or stacked, on a checkerboard, with the pixel size and the file size. Read from `GET /tasks/:id/changes/image` (5 MB limit, `nosniff`, sandbox CSP).
- Focus (native app): the keyboard stays in the diff. When the side or the find bar with the focus goes away (another file, scope or option), the working tree's side of the next diff takes the focus, also after a notice, an image or a read in between, and when a palette, a menu or a dialog gives the focus back to a side that is gone. The focus moves only from there, never out of the file list, the commit box or the comment box.
- Revert arrow (native app, T-0314, as PhpStorm): on a text diff that is not a conflict. Side by side (T-0448): a 24 px middle gutter between the sides (editor background, 1 px border at each edge) holds an `ArrowRight` (`>>`) on the first row of every change in view, always shown (on the top row while the first row is scrolled above it); the pointer on it shows the change as hovered. Inline: an `Undo` icon at the right of the change the cursor is in or the pointer is over (Zed's hunk control place). Tooltip "Revert this change". A click puts the last commit's lines of that change into the working tree (`GET` then `PUT /tasks/:id/file` with the read's version); the file is written only while it still has the shown text, else the error toast "The file changed. The diff is read again." Success toast "Reverted a change in <name>." with Undo. `Mod+Z` in the diff's editors (`NatamuxDiff > Editor`) undoes the newest revert (50 kept per task while the app runs), only while the file still has the reverted text. Buttons are off while a write runs. No `<<`: the last commit is not written.
- Hunk controls (native app, T-0316): in the working tree's editor the change the cursor is in or the pointer is over has **Comment** (`Chat` icon, tooltip "Comment on this change") at its right, before the inline revert icon. It picks the change's lines (the line after a deletion) and opens the comment box with them, as `Mod+Shift+A`. Side by side the right editor has only Comment and the left (last commit) editor has no controls; revert is the gutter's `>>` (T-0448).
- Native toolbar toggles (T-0316): **Ignore whitespace** (text diffs, on by default, Monaco's "ignore leading and trailing whitespace": a line that differs only there makes no change; side by side, the left side then shows those lines with the working tree's whitespace; files over 20,000 lines count whitespace) and **Show whitespace** (text and whole-file bodies, off by default; Zed's `show_whitespaces: all` in every editor of the app). Both are kept in `view.json` (`ignoreWhitespace`, `showWhitespace`).
- Native editor tools (T-0316), in the diff and in the editor tab: **Find** (`Mod+F`) opens a bar under the toolbar (diff) or the header (editor tab): the term box with the count ("N found" before the first step, "3 of 12" after it, "No results", "Invalid regex", "10000+" past the cap), Match case, Use regular expression, Previous (`Shift+Enter`), Next (`Enter`), Close (`Esc`). It searches the side that has the focus (the working tree when none), as the user types, on a toggle and when the text changes; matches use the theme's search colours; Enter starts at the first match after the cursor and wraps. A selection within one line becomes the term. Esc gives the keyboard back to the editor. **Go to line** (`Ctrl+G` on every platform): a small dialog that takes `120` or `120:5`; the diff uses the working tree's lines; the row is centred. **Go to symbol** (`Mod+Shift+O`): a dialog with the file's outline (tree-sitter), filtered as you type, `Up`/`Down`/`Enter` or a click; "No symbols in this file." without an outline. In an inline diff `Mod+'` closes or opens the change at the cursor; side by side keeps every change open. Indent guides show in every editor.
- Annotate (native app, T-0318, as PhpStorm): right-click the text of a diff editor: **Annotate with Git Blame**. A right-click on a line number does nothing yet: it waits for the Zed fork patch (the editors have no project). Each line then starts with `YYYY-MM-DD author` (the date in the author's time zone, as `git blame`; author cut or padded to 14 characters, `Not committed` for lines not committed), drawn as muted inlays (Zed's inlay hint style). Side by side: the right editor blames the working tree, the left one the last commit (its old path for a rename), from one click. Inline: deleted lines get none. Once on, the menu has the clicked line's commit (`<short sha> · author · date — summary`, cut to 80), **Copy Commit Hash** and **Close Annotations**. A newer read of the file asks again. A file git does not track: error toast "Not committed yet: nothing to annotate.". Not kept: another file starts with it off. Read from `GET /tasks/:id/blame`.
- Edit menu (native app, T-0350): a right-click on the text of any code view (editor tab, both diff sides, JSON tab) opens **Cut**, **Copy**, **Paste**, separator, **Select All**, with their keys. Cut and Copy are off without a selection; Cut and Paste are off for a read-only text. A press inside the selection keeps it. The blame items above follow after a separator. Line numbers and pinned rows still open no menu.
- Comment box docked at the bottom of the diff column: one line field that grows to 4 lines, label "Comment on line 12 for the agent" (or "on this file"), a ghost [Send now] (no key; pastes the one-off prompt into Terminal 1, as before) and the primary [Add comment] with `Mod Enter`. The field is full width; the two buttons sit in one row under it, at the right end, [Add comment] last, and the row wraps in a narrow pane. Add comment keeps the text as a draft (`POST /tasks/:id/review-comments`) on the quote's lines and side; else on the cursor line of the new side; else on the whole file. Success says "Comment added." and clears the box and the chip; a failure keeps both and shows the error. [Send now] says "Sent to the agent." beside the label. An error has its own line under the label and wraps, so all of it can be read. Stepping to a change moves the cursor, so the comment is about that line.
- Review comments (`ReviewComments.tsx`, `review-zones.ts`, `useReviewComments.ts`): the daemon keeps them and pins each to its code when the agent edits the file.
  - Inline: a Monaco view zone under the last line of each comment, on its editor (original for the old side, modified for the new side). It shows the id, lines, state and "outdated", up to 4 body lines (then "… more in the list") and the buttons. In the inline layout only new-side comments have a zone. Whole-file and outdated comments have none; they are in the list.
  - Buttons by state: draft [Edit] [Delete]; sent [Resolve] [Delete]; resolved [Reopen]. Edit opens the text in the list row.
  - List: a "Comments" section at the bottom of the file panel (under the file list, above the commit box; below the diff on a narrow window). Header: "Comments", "N open" (draft and sent), and a "Show resolved" checkbox (per view, not saved). Rows are grouped by file: id, lines, state, first body line; an outdated row shows the first 3 lines of its quote. A click opens the file and moves the cursor to the comment's line.
  - [Send N comments] (primary, `Mod Alt Enter`, works anywhere in the Changes tab) pastes all drafts to Terminal 1 in one prompt and marks them sent. It is off with the reason "Add a comment first. Only drafts are sent." when there is no draft. An error (for example no agent, or an agent that shows a permission or option menu) shows under it and the drafts stay drafts.
  - Read again on `review-comments.changed` and `workspace.dirty`.
  - Docs (native): the Source view of a text file of a task with a workspace has a quiet **Comment** button (tooltip "Comment on the selected lines", `Mod+Shift+A`) before Edit. It opens the comment box under the file: "Comment on spec.md, lines 3–4 for the agent", the field, [Cancel] and [Add comment] with `Mod Enter`. The lines are the whole lines of the selection, else the line of the cursor. The open box keeps its lines and text per task while the app runs, so it is back after a look at another task. No button in Rendered, while the file is edited, for an image or a file that is not text. Under it the **Comments** list (max 200, scrolls): the open comments on stage files and every other draft, grouped by file, with the rows of the Changes list and their buttons (draft [Edit] [Delete]; sent [Resolve] [Delete]). A click on a row shows its line in Source; a comment on code opens Changes. [Edit] never replaces a text in the box that is not saved, here and in Changes: it focuses the box and shows "Save or clear the open comment first" in the error colour (in Changes beside the label). When the edited draft was sent or deleted meanwhile, a box with no change closes; a changed text stays as a new comment on the same lines, with "The comment was sent or deleted without this text" under it (for a comment on code it stays under "Edit comment c2", to copy). A click on a stage-file comment in the Changes list opens Docs.
  - [Send back with N comments] in the header of that list (only with a draft, not for a finished task) opens the Send back dialog. It is off with the tooltip "Save or cancel the comment first" while the box changes a draft. With drafts the dialog picks the last `agent` stage, its button says "Send back with N comments", and a muted line under the reason says "Your draft comments go along, so a reason is optional."; for another kind of stage the button is "Send back" and the line says "This stage does not read comments, so your drafts stay here.". It makes `POST /tasks/:id/review-comments/send-back`. A refused send back keeps the dialog, the reason and the drafts.
- Ask about a selection (`features/files/monaco-ask.ts`): a non-empty selection in any editor of the diff (or a whole file) shows a secondary xs [Ask agent] button (`shadow-pop`) as a Monaco content widget at the cursor, above the line or below it. Name "Ask the agent about lines 12–14", tooltip `Mod Shift A`. The same action is `Mod+Shift+A` in the editor and "Ask agent about the selection" in its context menu. It adds the whole lines to the comment box: a chip "Lines 12–14" (left side: "(before the change)"; over 10,000 characters: "· too long to quote, only the line numbers are sent") with an xs [×] "Remove the selected lines", and the label "Comment on lines 12–14 for the agent". A successful send or another file drops it; a failed send keeps it.
- Native diff (T-0402):
  - The find bar has **Match whole word** between Match case and Use regular expression, as the editor tab's (4.33). It has no Replace row: the sides are read-only.
  - **Open in editor** (icon button after Copy path, `F4`, and **Open in Editor** in the diff's right-click menu above the blame items): the file in the editor tab, the cursor on the line of the diff's caret (from a line of the last commit: the nearest line of the working tree; no side focused: the first line of the first change). Off for a deleted file, an image, a binary file and a file too large.
  - A gap row (collapsed unchanged lines between two changes) carries, centred over its line, a chevron icon and `N unchanged lines` (xs muted, on the editor background), on both sides. A click shows those lines; the opened gaps are kept while the same file shows with the same options. The row is drawn over the side: not text.
  - Changed words: marked when both sides of a change have lines, at most 20 each. A change with sides of unequal size, or of more than 5 lines, shows none when more than half of its tokens changed.
  - While a side's scrollbar shows, its left third has a mark per change (added, modified or deleted colour by the kind of the change, at least 2 px high).

### 4.25 Table (`features/tasks/TaskTable.tsx`)
- Frame: radius 8, 1px line, bg surface. Header 32, sticky, 12/500 muted, bottom border line. Rows 40 fixed, bottom border line, cells pad x 12, one line, ellipsis (fixes NAV-06, RA-06).
- Columns (container query on main):

| Main width | Columns |
|---|---|
| >= 1160 | Id 72 (mono 12 muted) · Task (flex, min 240) · State 128 · Agent 120 · Branch 200 (mono 12) · Changes 88 (right) · PR 120 · Cost 88 (right, only when some task has usage) · Last activity 104 (right) |
| 760-1159 | Id · Task · State · Changes · Last activity |
| 560-759 | Id · Task · State · Last activity |
| < 560 | card list: 56px rows: glyph + title (13/400) / id mono · state text · age (12 muted) |

- Cost column: sortable, tasks without a price last. Only in the full set (main width >= 1160), and hidden when no task has usage. Text 13: `$0.84`, `<$0.01`, or `-` for a task without usage. Tooltip: "<tokens> tokens, estimated at API list prices".
- Age column removed; created time goes in the Last activity tooltip (NAV-08). Changes and PR columns are hidden when no visible row has a value (NAV-08). Last activity cell is `white-space: nowrap`, min 72 (NAV-07).
- Task cell: title 13/400 truncate + label chips after it (relation "part of T-0014" / "waits for T-0009" or "waits for a free agent slot", repo when several repos), never wrapping. In a narrow cell the title gives room first, down to its first 8 characters (a shorter title stays whole); then the task labels, "part of" and the repo; then "waits for". A relation or repo chip that gives room ends in an ellipsis and has its full text as tooltip; labels are clipped. Running activity shows in the Agent column as 12 muted text instead of a second line.
- Whole row is the click target (stretched button over the row, `cursor: pointer`), hover bg-hover, selected bg-selected (bg-selection-active when the table has focus) (RA-26, RA-28).
- Sorting: headers are buttons with `aria-sort` and a 12px arrow; click cycles asc/desc. Default sort is stable: state group (needs-input, review, failed, blocked, running, idle, ready, draft, done, cancelled), then id descending. Live updates never reorder rows while the pointer is over the table or within 2s after a keyboard move; they apply on the next pause (fixes NAV-05).
- Keys: the table is one tab stop (roving on rows); Up/Down/j/k, Home/End, Enter opens the workspace, `i` toggles details, Shift+F10 row menu: Open workspace, Show details, Add subtask… (`ListPlus`, after Show details; only for a task with no parent), the actions for its state, copy items, Cancel task, Delete task.
- Overflow at intermediate widths: right-edge fade + visible thin scrollbar (NAV-03).

### 4.26 Board card (`features/tasks/TaskBoard.tsx`)
- Column 272 wide, full available height (`flex-1`, own scroll, NAV-21), gap 12, bg `color-mix(in srgb, var(--surface) 60%, transparent)`, radius 8, pad 8. Header 36: state chip + count badge + collapse chevron.
- Card: pad 10 12, radius 8, bg surface, 1px line, gap 6. Line 1: id mono 12 muted, quiet chip, age 12 muted right. Line 2: title 13/400, max 2 lines. Line 3: meta 12 muted (agent, `+12 −3`, PR #, waits for).
- Needs-you cards (needs-input, review, failed, blocked, and a pull request that needs you, in the needs-input color): 2px left border in the state color ("tint means look here"). Others neutral.
- Hover border line-strong; selected border accent + 1px accent ring; focus ring 2px.
- The state filter controls which columns show. Done and Cancelled are hidden behind a "Show finished" toggle in the view header. Empty non-finished columns show "Nothing here" 12 muted. Edge fades on horizontal overflow.
- < 768: one column at a time, a Segmented/scrolling chip row of states at the top.

### 4.27 Details panel sections (`features/tasks/TaskDetail.tsx`)
- Header 40: id mono 12 muted, then icon buttons 28: Edit (`Pencil`, `E`), More ("..."), Close (`X`, `Esc`). In page mode (< 768) Back (`ArrowLeft`) replaces Close.
- View tabs under the header (36): **Progress** and **Details**. Progress is the task progress of `design-task-stages.md` 7.5, in one column, so the user can watch the terminal and approve a stage without a tab change. The view the user picks is remembered for all tasks (`natamux.details-view`). Until then, the details beside an open workspace show Progress, and beside the list show Details. Edit always shows Details. The palette command "Show the task progress" and Send back open Progress. Opening Progress scrolls the current stage to the middle.
- Progress, a branch: a path not taken is one folded row (chevron, name, condition, **Not taken**, stage count). Its button has `aria-expanded` and `aria-controls`; it opens to the stage cards (`design-task-stages.md` 7.5).
- Progress, the current stage card while the stage needs the user (T-0115): needs-input or failed, and no check or agent reason in the reasons box: a box with the reason (amber `bg-signal-soft` for needs-input, red state tone for failed; "The agent asks: <question>", "The agent is waiting for your answer in its terminal.", "The agent ended its turn. Reply in the terminal, or resume it.", or the failure reason, else "The agent failed."). Actions: wide primary [Approve] (tooltip with the `a` key) or [Approve anyway] first, then a row: [Answer in terminal] (secondary xs; needs-input with a question, and only for the task of the open workspace: shows its Terminal tab and focuses the waiting terminal; a sheet over the workspace closes first), [Resume] (ghost xs, busy while it runs), an agent picker and [Start agent] (idle, needs-input and failed; the picker shows the agent that goes on with the stage, and another pick takes its place; the pick is for that stage only, and is cleared once the agent started), [Mark as done], [Skip], [Send back]. Under the row, for an agent stage that failed at a plan limit whose reset time is known and ahead: [Resume after the reset, in 2h 10m] (outlined, tooltip "The agent starts again on its session once your plan limit resets"); once clicked, the muted text "Resumes after the limit resets, in 2h 10m" with [Cancel] (ghost), and "The limit has reset. Resumes soon" from the reset until the stage runs. Not on a phone this is the one place with the reason and these actions; the details are their own column, so a state change never resizes the terminals.
- Progress, after a restart that cut the agent's turn: the same amber box with the daemon's reason ("Natamux restarted and cut this agent's turn. …", or that its background work is gone) and **Resume**. There is no button for all tasks at once: each stage is resumed by its own click, and the event names the stage of its card. **Resume** of the whole task (row menu, palette, the action row of Details) names no stage: when more than one stage of a group waits, it resumes none and a toast says to use the stage cards.
- Progress, when a prompt could not be typed to the agent for a minute, or before Natamux stopped: the same amber box with the daemon's reason ("Natamux could not type the prompt of the implement stage: there is unsent text …") and **Resume**, which types it. **Resume** and **Send back** that would type into unsent text or a dialog change nothing, and show the daemon's text as any refused action does.
- Progress, a stage card with usage: under the card, a 12px muted line `$0.42 est. · 610K tokens` (tokens alone when no price).
- Progress, a stage card not reached yet: a ghost `xs` button **Skip** under its finish rule marks it to skip (`design-task-stages.md` 3.9). A marked card says **Will be skipped** in its chip, has a muted title, and the button reads **Don't skip**. No button on a task that is done or cancelled, or on the context stage.
- Title block pad 16: task title 16/400 (wraps), chips row (state, priority, labels) gap 6.
- Action row: primary state action (`button primary`), secondary actions, agent action (Start agent / Restart agent / hidden while running, WS-17). Label above in caps "Actions" only in the narrow page mode.
- Banners (when relevant), pad 10 12, radius 6: quiet ("No sign of life for 12m. The agent may be stuck.") and waiting ("Waits for T-0009 to be done"; with a cancelled one, "Waits for T-0009 (was cancelled)"; never for one that the task started with; a ready stage that `agents.maxRunningAgents` holds, when no task holds it, "Waits for a free agent slot", also on its subtask row; all of them also on the board and table chips), bg signal-soft, 1px signal-line.
- Sections, each a disclosure with a 28px header button (chevron 12, caps label, optional count badge, optional right action); open state remembered in localStorage per section: Notes (description; empty state "No notes. Add some with Edit.", NAV-11), Workspace (Branch with copy, Folder with copy, "Dev ports 20190-20199 (first is $PORT)", [View changes] [Remove workspace]) , Pull request (link, muted summary `open, checks pass`, [Check now]; when the project's last GitHub check failed and the pull request is not merged or closed, a warning line between them `Last checked 52m ago: <first line of the error>`, or `Not checked since the daemon started: <error>`; nothing in offline mode, and age alone is no warning), Usage (T-0141: hidden when the task never had an agent; head line `$1.84 est. · 2.4M tokens`, tokens alone when no model has a price; table Stage · Agent / model · Input · Cache (read + write) · Output · Cost, cost `$0.84`, `<$0.01`, or `—` with the tooltip "No price for <model>"; foot note "Estimated at API list prices. A subscription is billed by its plan." and "Cursor does not report usage." when the task's agent is Cursor; "No usage yet." when empty), Subtasks (per subtask: id, title, state chip, then `stage · PR #851 open · summary`; one that asks its parent has the warning badge "Asks the parent · 12m" on that line, the question under it, and an answer box on a click; docs/design-delegation.md 5.6), Tries (only when > 1), Details (repo, depends on, created, updated), Activity.
- Field rows: grid `96px 1fr`, gap 8, row min 24, label 12 muted, value 13; copy icon button 24 appears on row hover/focus.
- Edit mode: the title block and Notes become the form (no duplicate title, NAV-09); focus moves to the Title field; sticky footer 52 with [Cancel] [Save `Mod Enter`].
- "..." menu: Save as template / separator / Cancel task (danger, confirm) / Delete task (danger, confirm).
- Copy: "Run 2 more tries" (not "Try 2 more in parallel / Fan out"), "Keep this try, cancel the others" with confirm, "Tries of T-0002" (not `tries-t-0002`) (NAV-14). Fan-out lives in the "..." menu and is hidden for running tasks (WS-17).
- Activity: relative times with exact time tooltip; repeats grouped ("Details edited ×4 · You"); actor "You" / "Agent" / "Daemon" (NAV-12). A turn end shows the last line the agent wrote: "Agent finished its turn: <line> · Agent"; turn ends with different lines are not grouped. In a blurred project that line is left out, and a notice stops with "…" before the text it quotes of another agent.

### 4.28 Status bar items (`features/app/StatusBar.tsx`)
- Item: height 24, pad 0 6, radius 6, gap 6, icon 14, text 12/16 muted; hover bg-hover + ink; clickable items are buttons with tooltips. Bar pad 0 6, gap 2.
- Left (workspace-wide, high priority): Live dot (6px add / signal) + "Live"/"Reconnecting" (tooltip explains); "3 running" (click: filter Running); "2 need you" in signal (click: jump palette scoped to needs-you); background jobs (priority 4, hidden with no job): `Spinner` + "Pushing · T-0135" for one job (no task id for a job without a task), "2 background jobs" for more, tooltip "Show background jobs", accessible name = its text. Click opens a menu upward (`Menu` with its own trigger): one row per job, oldest first, label + hint "<task id> · <elapsed>" (12s, 3m, 2h; clock of `useNow`). A row opens its task; a row without a task is disabled. The open menu follows the jobs as they start and end, and closes with the last one. Data: `GET /jobs`, then `jobs.changed` (T-0135).
- Index job (T-0434, desktop app): a job of kind `index` with `progress` shows a 48x4 bar in place of the spinner: track `border.variant`, fill `text_accent` (the plan limits bar's look), and "Indexing natamux 42%" for one job. With several jobs the item keeps "N background jobs" and shows the bar of the index job with the most files left. Tooltip for one job: "Building the code index of natamux: 12 000 of 31 000 files. Go to definition works when it is done." The jobs menu row has the label, a 64x4 bar and the hint "12 000 / 31 000 · 18s". Under 1024 the label drops first and the bar stays. Done: the item goes away as other jobs do, no toast.
- Index failure (T-0434): a build that fails ends its job and shows one error toast "Could not index <project>: <reason>"; the daemon sends it as `index.failed` with `{ repo, reason }`.
- Plan limits (desktop app, after the jobs; none until an agent told its limits): a 24x4 bar and "Claude 84% · 5h" for the agent whose window is nearest its limit; muted under 80%, warning from 80%, error at 100%; only "84%" under 1024. Tooltip "Show plan usage". Click opens a menu upward: header "Plan usage", one row per agent, most used first (name, 64x6 bar, "84% 5h · 41% week", "resets in 2h 10m"), then "No limit data: <agents of tasks of the last week that told none>". A window that passes 80% toasts once ("Claude Code used 84% of its plan limit."; several at once: "N agents are above 80% of their plan limit: …"); the limits seen when the app opens do not toast. Start a task's agent list adds " · 84% · 5h" or " · full". Data: `GET /limits`, then `limits.changed`.
- Right (lower priority, drop labels first): Projects (`FolderGit2`), Import issues (`Download`), Notifications (`Bell`; blocked state `BellOff` with tooltip "Notifications are blocked. Allow them in the browser's site settings."), Keyboard shortcuts (`Keyboard`, `?`), Account menu (`CircleUser`): Settings… (`Settings`, Mod+,, opens the Settings dialog), separator, Theme (System / Light / Dark), UI size (Compact / Default / Large), Keyboard shortcuts, Report an issue (`Bug`, opens a new GitHub issue in the browser), separator, Sign out (confirm dialog "Sign out of Natamux?" / "This removes the daemon token from this browser. Your tasks keep running."). The desktop app has no Sign out and no separator before it: its preload puts the token back on every load. Theme and sign out are no longer two 21px icons side by side (NAV-19).
- No shortcut hint text in the bar.

### 4.29 View header and workspace header
- View header 44, pad x 16, border-bottom line: title 15/600 + count badge (NAV-31), then the state filter (4.30), then right: Show finished (board only), Segmented Table/Board (`aria-label="Layout"`, options "Table", "Board", NAV-22).
- Workspace header 44, pad x 16: id mono 12 muted · task title 16/400 truncate (wraps to 2 lines < 768) · state chip (needs-input, failed and review: a button, tooltip "Show in progress", that opens the details on Progress with the current stage in view, T-0115) · branch chip (mono 12, middle-truncated, copy on click, tooltip full name, WS-27) · right: [Push ↑2] secondary (label shows the commits that `origin/<branch>` does not have, and `↓N` when origin has commits the branch lacks; "Publish branch" when origin has no branch of this name; `aria-disabled` + tooltip with the reason when nothing to push, origin is ahead, no `origin` remote or no branch, WS-05), [Create PR] primary (`aria-disabled` + tooltip "Push first" when nothing is pushed/no commits; nowrap, RA-07), details toggle. Below 768 Push/PR move into a "..." menu.
- Git action results go to toasts, never a status line inside the header (fixes WS-09 layout shift). A done or cancelled task shows no Commit…, Push or Create PR: its finished banner offers the next git step. [Open pull request] stays.
- Needs-input banner (`features/workspaces/NeedsInputBanner.tsx`) when the task is needs-input or failed, on a phone only. Wider screens have the reason and its actions in the current stage card of the details (4.27, T-0115), and the header has no notice, so its height and the terminals never change with the state. The review banner (`features/workspaces/ReviewBanner.tsx`, "Ready for review: <stages>", [Approve] [Send back]) is the same. On a phone both are a row under the header (the details are a page there and would hide the terminal): 40px, bg signal-soft, top+bottom 1px signal-line, `CircleQuestionMark` 16 signal, text "The agent asks: <question>" (from the latest needs-input event payload; fallback "The agent is waiting for your answer in its terminal."; an agent that ended its turn without `natamux done`: "The agent ended its turn. Reply in the terminal, or resume it."), right: [Answer in terminal] (focuses Terminal 1) [Resume] (WS-08). On a phone it is the one place in the workspace with the reason, on every tab.
- Finished banner (`features/workspaces/FinishedBanner.tsx`) under the header of a done or cancelled task (40px; 200ms fade, none with reduced motion). The terminals of a finished task end and the wrap-up takes their place, so this row does not resize a live terminal. Tone of the state (`data-state` done or cancelled), `CircleCheck` or `Ban` 16. Text: **Task done.** / **Task cancelled.** and the next step, the first that matches (`lib/finished.ts`): files not committed → [Commit…]; commits not pushed → [Push ↑N]; commits and no pull request → [Create PR]; pull request open → [Open pull request]; else "Nothing is left in the workspace." → [Remove workspace]. [Remove workspace] is always there; with files not committed it is `aria-disabled` and "Commit or discard them first" shows beside it (web). In the app it stays enabled and its dialog lists the files first. While git is read: only the title and [Remove workspace] as a secondary button.
- Wrap-up (`features/workspaces/WrapUp.tsx`): the Terminal tab of a done or cancelled task. It opens no terminal. Card "Wrap-up" (rows 44: mark 16, text, detail 12 muted, one xs action): changes, push, pull request (merged, open, draft, closed, none), branch (merged and deleted on removal, or kept with N commits). Card "Terminals": terminals still running (program · running, [Open] [Stop] that asks first), then the terminals the task ended, with the agent, the stage that ran there last and the end time, and [Show last screen] (a dimmed monospace block, max 240px, the last 200 lines the daemon kept). [Reopen agent] (xs, before [Open a new terminal]; tooltip "Starts <agent> again in Terminal 1, on its last conversation. The task stays done." or "…stays cancelled.") shows when an agent is known (the one that ended in Terminal 1, else the task's) and no agent runs in Terminal 1; it is busy while `POST /tasks/<id>/agent/reopen` runs, then shows the terminal panes, where Terminal 1 has the "Restoring <agent>…" spinner; a failure toasts "Could not reopen the agent." and stays. [Open a new terminal] shows the terminal panes, with [Back to wrap-up] in the tab row.
- Add subtask dialog (`features/tasks/AddSubtaskDialog.tsx`, size sm), one for the sidebar row menu and the table row menu. Title "Add a subtask to T-1". One field, label "Title", focused. Footer [Cancel] [Add subtask]; [Add subtask] is disabled while the title is empty or the request runs; Enter and Mod+Enter submit. Success: the dialog closes, toast "Added T-5 to T-1", focus returns to the row. Error: the toast shows the daemon's message; the dialog stays open with the title.
- Remove workspace dialog (`features/workspaces/RemoveWorkspaceDialog.tsx`), one for the banner, the details and the row menu. Files not committed: title "N files are not committed", up to 5 paths with their letter, [Close] [View changes] [Commit…], no remove. The app adds [Remove anyway] before [Commit…]: it shows the remove view with a first error row "Discards N files that are not committed." and the button [Discard and remove], which sends `force=true`. Otherwise "Remove the workspace of T-1?": rows "Deletes the folder" + path; "Files that git ignores go too: .env, dev.sqlite." (up to five names, also what the archive leaves in `.natamux-task/`, then "and N more"; no row when there are none; "Could not check for files that git ignores." when the read failed or took over 5 s; the button does not wait for it; not when detaching); "Ends N terminals. Nothing runs in them." or one warn row per program ("Stops node in Terminal 7", button then reads [Stop it and remove]); "Stops the agent. T-1 stays running." for a task still at work; checkbox "Also delete the branch" (on and enabled only when the branch is merged, else off, disabled, with the reason); "Keeps the task, its notes, docs and history." Cancel has the focus. While the daemon works the dialog stays, the button shows a spinner and "Removing…", Escape and the scrim do nothing; an error shows inside as an alert. That includes the first failure of the project's cleanup script, with its exit code and last lines; the same button then removes the workspace.
- After removal a done or cancelled task shows a summary card (max 520) instead of "No workspace": glyph 32, "T-1 is done" / "T-1 was cancelled" (gets the focus when the old view had it), "Its workspace was removed. The task, its notes, docs and history stay.", pull request, branch ("Deleted" or "Kept: <name>"), finished (the time of the last event that moved the task), [Open pull request] [Show progress] [Start a follow-up task].

### 4.30 State filter (`features/tasks/StateFilter.tsx`)
- Main >= 900: chip buttons 24 high (dot + label + count, radius 6, `aria-pressed`). The row measures itself; chips that do not fit fold into a "+N" menu button (checkbox items). Needs-you states come first. Never clipped (NAV-04, RA-05).
- Main < 900: one "State" button (`ListFilter` + current value, e.g. "Running · 3") opening the same checkbox menu.
- The filter drives both table and board (NAV-21). Counts follow the active search (NAV-15).

### 4.31 Project settings (`features/projects/ProjectSettingsDialog.tsx`, `StageList.tsx`, `StageDetails.tsx`, `StagePicker.tsx`, `SkillPicker.tsx`)
- Dialog `xl`, title "Project settings of <project>". Tabs **Stages** (default), **Issues** and **JSON** (sticky under the header). All edit one draft: the text of `.natamux.json`. JSON that does not parse, or settings outside `stages` that break the rules, keep the JSON tab open with the error.
- Stages tab, top to bottom: pipeline preview (4.32); stage list (left, 352) and details (right) side by side from 1024; one column below. Below 640 the details (or the stage picker) take the place of the list, with **Back**.
- Issues tab: a fieldset "Open a GitHub issue for a task" with one native radio per `tracker.createIssue` value (label 14, the trigger in words; "Default" badge next to `manual`), disabled with the line "Issues are off: tracker.type is none (JSON tab)" (12 `--signal`) when there is no tracker. Under it, a list "Where the issue comes from" (12 muted): `gh issue create`, title, body.
- Footer: the line "New tasks use this pipeline. Tasks on their way keep their stages, but use the new prompts and approvals." (12 muted; not on the Issues tab), then **Reset to default** (ghost, asks, only changes the draft), **Import…** (ghost; hidden file input `.json`, max 1 MiB; reads the file, then asks once when the draft has edits or the file sets `check`, `command` or `args` on any stage, listing each as `<name> (<id>) · <field>: <value>`; only changes the draft), **Export** (ghost; downloads the draft as `<project>.natamux.json`; `aria-disabled` "Fix the JSON first" while the draft is not readable), the problem count (`role="status"`: errors `--danger-text`, warnings `--signal`), **Cancel**, **Save** (`Mod Enter`; `aria-disabled` with the reason while there are errors, or while nothing changed and the file is not broken).
- Native app only: the tabs are **General**, **Stages** (opens first) and **JSON**; there is no Issues tab. **General** holds a "Project" section (Agent send backs, Pause idle agents after (minutes), Branch name, each with the default dot and Reset icon, default = empty) and a "GitHub issues" section (the radio group, the tracker-none line and the three bullets). Arrow keys on the tab bar move between the 3 tabs. The footer is one line, no wrap: the path (truncates first) and an info icon whose tooltip is the pipeline note (not on General), then the problem and warning counts, a **...** icon button (menu: Reset to default, Import…, Export, which is off with "Fix the JSON first"), **Discard** and **Save** (`Mod Enter`). The page body and the flow chart use Zed's overlay scrollbar (the terminal's); `--shot` hides it. JSON tab: the editor wraps long lines (no horizontal bar), its own scrollbar runs along the box's right border from top to bottom and shows only the thumb (no markers, no track line), and a `Copy` icon button (tooltip "Copy JSON", toast "Copied the JSON.") sits at the right of the `.natamux.json` title row; it copies the draft as shown.
- Stage row (`--row-h`): drag handle `GripVertical` 14 `--faint` (drag only), native checkbox with `role="switch"` named "<stage> on", a button with the kind icon 14 + name + marks (`UserRound` 12 waits for approval, `Pencil` 12 custom prompt; the name says them, for example "Spec, waits for approval, custom prompt, off"), and a "..." menu: Move up (`Alt+Up`), Move down (`Alt+Down`), Run alongside the stage above (agent and manual stages; disabled with the reason as hint) or Run on its own, separator, Remove (danger; asks first, as the stage loses its prompt and settings). A stage that is off is `--muted` with a line through. Selected: `bg-selected`. Problems of a stage sit under its row, 12, with `CircleAlert`.
- A group is one block (radius 8, 1px line, `bg-raised`, pad 4) with a caps header (its name, "side by side", drag handle for the whole group), then its rows.
- Drag and drop: native HTML5 drag events. A 2px `--accent` line shows where the row lands. Dropped on a row of a group, an agent or manual stage joins the group when it has room.
- Kind icons: context `BookOpen`, agent `Bot`, review `Eye`, testing `FlaskConical`, release `Rocket`, manual `Hand`.
- Details: header (kind icon 16, name 15/600, kind, id in mono, catalog sentence), then fields as fieldsets with label 12/500: Name; Wait for my approval (checkbox; "Open the pull request when I click" for release; checked and disabled with "This stage is a check by a person." for review and manual); Tasks can run it as a workflow (agent; checkbox, with Default or Changed against the catalog, and a muted note); Prompt (agent, testing; monospace textarea; chips `{title}` `{description}` `{dir}` `{ref}` and **Insert skill** above; the fixed line "When you are done, run `natamux done --summary '<what you did, found and left, in 3 sentences>'`, unless the steps above say not to." below); Run in a terminal of its own (`ownShell`; agent stages with an output outside a group, and any other stage with it on, such as a stage in a group; checkbox with Default or Changed against the catalog and a muted note; off keeps `agent` and `args`); Agent and Arguments (agent and testing stages; the help names Terminal 1, Terminal 5 or a terminal of its own; Arguments also on any stage with `args`); Command (testing, and any stage with `command`; elsewhere the help says the stage does not use it); Check command (every stage; mono); Output file (agent); Required sections (one per line); Finished when. A value that can differ from its default shows a "Default" badge (`bg-badge`, muted), or "Changed" (`bg-signal-soft`, `--signal`) and **Use default** (ghost xs).
- Native app only: the details have a small caps **BASIC** block (Name, approval, end the terminal or the Terminal 1 line, Agent, Prompt) and a closed **Advanced** disclosure row (Arguments, Command, Check command, Output file, Required sections, Finished when, workflow, CI, own terminal) with a muted "· N changed" or "· all default". It opens by itself when one of its fields has a problem. The open state is kept per page. A checkbox note is a tooltip on its label. The Default / Changed pills are a 6 px dot (outline when default, warning colour when changed) and, when changed, a Reset icon button "Reset to default": a field has the dot before its label and Reset at the end of the label row; a checkbox row has the dot and Reset at its end. Layout follows mockup A (T-0285): the list and the details are two cards (300 px list, radius 8); list rows 28 px with the waits icon, prompt pencil and Custom tag at the row's right end; the details header has the kind icon in a 28 px box; sections pad 10 14; fields are a 20 px label row over a 24 px input; Advanced puts Arguments | Command and Check command | Output file in two columns; branch details show the paths in order and an **Edit branch** button. A stage whose id is not in the catalog is **Custom**: an accent "Custom" tag in the list row and the details header (details of a catalog stage show a muted "Built-in"), a solid accent ring and a small badge in the flow chart (catalog nodes keep the dashed ring), and a legend "Built-in · Custom · Waits for you" beside the chart title "Pipeline".
- A branch is one block like a group, with a caps header (its name, "branch of <n> paths") and one sub-list per path ("<path>, stages"), each stage a normal row. The list header has **Add branch** next to **Add stage**. Its "..." menu has **Remove branch** (asks first). Stages move into a path, between paths and out of the branch with Move up and Move down; context, release, groups and branches never enter a path.
- Branch details (`features/stages/editor/BranchDetails.tsx`): region "Settings of <name>", Branch name, then an ordered list "Paths, checked in order" with one card per path (radius 8, 1px `--line`, `bg-raised`, pad 12): Path name; **If** with selects "Condition type" (**File has text**, **Command succeeds**) and "Condition holds" (**holds**, **does not hold**); the fields of the type (File, Section (optional), Text to look for, or Command; errors under the field, 12 `--danger-text`); **Make this the Otherwise path** (last path only); the stages of the path with "Add a stage to <path>"; **Remove path** (ghost xs; asks when the path has stages; disabled at 1 path). **Add path** is hidden at 4 paths.
- Stage picker (Add stage): replaces the details. Search field "Search stages", catalog stages not in the pipeline by phase (caps titles), each a row with name, sentence, kind and default approval; **Custom stage** opens a form (Name, Id from the name, Kind, Output file for agent) with errors under the fields.
- Native app only: the list header is "Stages" and one `+ Add ▾` dropdown (24 px) with **Built-in stage…**, **Custom stage…**, **Branch…** and **Side by side…**; each opens a dialog on the dialog layer, and the details never show the picker. **Built-in stage…**: dialog (medium) "Add stage" with the search field (focused) and the picker rows by phase in a list with Zed's scrollbar and **Cancel**; Up and Down move the active row, Enter or a click adds the stage, closes the dialog and selects it. **Custom stage…**: dialog (small) with Name, Id, Kind, Output file (agent), the note "It waits for your approval. You can change that." and **Cancel** / **Add stage** (same rules and errors as the form). **Side by side…**: dialog "Run stages side by side" with an optional Group name (placeholder: the picked names), a checklist of the agent and manual stages not in a group (kind icon, name, Built-in / Custom tag; stages of a path under the path name), the counter "N of 4", the note "They move next to the first picked stage and start together." and **Cancel** / **Run side by side** (off until 2 are picked). More than 4 and stages of another place (top level or another path) are off, with the reason as tooltip. The picked stages become one group where the first of them is, in list order. A group header has a hover **...** menu: **Edit group…**, **Move up**, **Move down**; **Edit group…** opens the same dialog filled in, with **Save group** and **Split group** (danger text, left: each member runs on its own, in order); a group keeps 2 stages at least. **Branch…**: dialog (medium) "Add a branch" with Branch name, the path cards (Path name, If [type] [holds], condition fields, Make this the Otherwise path, Remove path), **Add path** (up to 4), "N of 4 paths" and **Cancel** / **Add branch**; it starts with Path 1 "File has text" and Path 2 Otherwise, and nothing reaches the draft before Add branch. **Edit branch…** (top of the branch row's **...** menu, and in the branch details) opens it with the branch's values and **Save branch**. The branch details show a read-only line per path (its name and condition), **Edit branch…**, and each path's stages with **Add a stage…**.
- Skill picker (Insert skill): a box under the chips (`bg-popover`, `--shadow-1`). Search, the daemon's notices, groups **Project**, **Plugins**, **Only on this machine**; each skill: name in mono, description, the agents that have it, warnings in `--signal`. Escape closes it first, then the screen.
- Closing with changes asks "Discard your changes?". The page reads the file again every 2 s while the window has focus: a file that changed with no edits in the draft becomes the draft at once, with no alert. A file with the same settings in other bytes (line ends, key order) shows no alert either. A file that changed under edits (or a save answered 409) shows an alert with **Reload** (drops the edits) and **Overwrite** (danger: reads the file again and saves the keys the person changed over it; the other keys keep the new file's values. `stages` merge per stage id, also inside groups and branch paths: stages the person did not change keep the new file's values, a stage both changed keeps the fields of both, and on the same field the person's value wins; a file with no `stages` now takes the draft's stages as a whole). A second click on Overwrite while it saves does nothing.

### 4.32 Pipeline preview (`features/stages/editor/PipelinePreview.tsx`, `.pipeline*` in `styles.css`)
- The pipeline of the draft, not the saved one. Stages that are off are not drawn. Box: radius 8, 1px line, `bg-raised`, pad 12 16; scrolls sideways when wide.
- Node (104 wide, radius 8): the "not reached" marker of `StageMarker` (24, `.stage-node[data-status="upcoming"]`) with the kind icon inside, the name under it (12, one line, ellipsis). Marks at the marker's right corners on a 14 circle (`--popover`, 1px `--line-strong`): `UserRound` top (waits for a person), `Pencil` bottom (custom prompt). Hover `--hover`, selected `--selected`. The tooltip says kind, approval, agent and model (`Agent: <label>` or `Agent: task's agent`, `Model: <x>`), output file and command.
- Agent line (`.pipeline-agent`): only for a stage that starts its own agent (`takesOwnAgent`, with `agent` or `args` set). Under the name: `AgentIcon` (12, `Bot` for the task's agent), 4 apart, then the model from `args` (`--model x`, `--model=x`, `-m x`), else the agent label, else "Task's agent". 2xs, `--muted` (`--ink-2` on hover or selected), one line, ellipsis. The node's name for a screen reader adds "runs <agent>, model <x>". When one node has the line, the chart gets `data-agents`: `--lane` grows by the 2xs line and 4, and every node takes that height, so lanes stay in step. Below 640 the line sits after the name in the row.
- Lines: 2px dashed `--muted`, from marker to marker. A group forks into one lane per stage (lanes 4 apart) and joins before the next step.
- A step with an error: the marker gets a `--danger-text` ring, the name turns `--danger-text`; a group with an error gets red fork lines.
- A branch is a diamond **If** node (`.pipeline-if`, `.pipeline-diamond`), then a fork (`.pipeline-fork`) with one lane per path (`.pipeline-path`) and a join. Each lane has a condition label (`.pipeline-when`: path name, then `if <file> has "<text>"`, `NOT` for a turned-around condition, or Otherwise; the tooltip has the full text) and its stages in a row. Without an Otherwise path, a dashed line (`.pipeline-skip`) says "No path holds → skip to <next>". A path with no stage that is on is not drawn.
- Accessible (branch): the **If** node is a button "Branch <name>, one path of <n>"; the fork is a list "<name>, <n> paths, checked in order" with a list "<path>, stages" per lane; under the chart a list "Paths of <name>" says each path, its condition and its stages.
- Below 640: top to bottom. Nodes are rows (marker, then name); a group branches off the main line, one row per stage. A branch is an "If · <name>" row, then one bordered card per path with its condition.
- Still: no motion, so it reads the same with reduced motion. Light and dark through tokens only.
- Accessible: an `ol` named "Pipeline: Context, then Spec, …, then Test spec and Implement side by side, …"; a group is a nested list "<names>, side by side"; each node is a button named like the stage row, and a click selects the stage.

### 4.33 Files explorer and editor tab (`features/files/FileTree.tsx`, `FileEditor.tsx`, `MonacoFile.tsx`, `TerminalView.tsx`)
- Place: the **Files** tab of the details (`Progress | Files | Details`), only for a task with a workspace. In the details, not in a workspace tab, so the terminal stays in sight for a drag. A stored `files` pick shows **Progress** for a task without a workspace.
- Header (32, like the Changes list): the hint "Drag a file onto a terminal to type its path." and **Refresh** (xs icon button).
- Tree: rows of `--row-h`, the row recipe of the Changes tree (4.24): indent 12 per level, chevron for a folder, `FileIcon` for a file, the name, then `edited` (2xs, `--signal`) for an unsaved draft, then the status letter in its tone. A folder with changes below gets the 6 px dot in `--modified`. Folders first, then files, each by name with numbers in order. One request per folder, when it opens; open folders are kept per task while the page lives. `workspace.dirty` reads the open folders again.
- Native tree rows (T-0445, as PhpStorm): a row of the Files tree, the Changes file panel (list and tree) and the Docs list is 24 px high (`TREE_ROW_HEIGHT` in `components/text_size.rs`, in rems, so the UI size scales it); the loading skeletons use the same height. Text 13 px, icons and the 12 px indent stay. A folder row shows the chevron, then a folder icon (small, muted, the same for open and closed), then the name; the root row too. File rows do not change. Pickers, popups and the sidebar keep their own row heights.
- Native root row (T-0433): with **Show root folder** on (Settings, Editor, group Explorer, on by default; `view.json` `showRootFolder`) the first row is the task's folder, named after the last part of its path (the task id while it is not known), open at first. Every other row sits one level below it; Left on a top row goes to it. Folding it hides the rest; its fold is not kept, and a file opened from elsewhere opens it. It gets the modified dot while any file changed. It does not drag (the drop would type `/`). Its menu's **Copy Path** gives the task folder; **Copy Relative Path** is off. With the switch off the tree has no root row.
- Keys: the roving tree of the Changes list: `Up`/`Down`/`Home`/`End`, `Right` opens or goes to the first child, `Left` closes or goes to the parent, `Enter` or `Space` opens a file or toggles a folder, type-ahead. `role="tree"` "Files of the worktree", rows `treeitem` with level, position and `aria-expanded`; the open file is `aria-selected`.
- Drag: a row puts `{ path, kind }` under the type `application/x-natamux-path-<task id>` and the path as `text/plain`. A terminal of the same task (`TerminalView`, open terminal only) shows a 2 px `--focus` outline inside while the drag is over it, and on the drop pastes the path from the worktree root (folder with `/`, quoted in `'…'` when it has other characters than `A-Z a-z 0-9 . _ / @ + -`), then a space, with xterm `paste` (bracketed paste), no Enter, and takes the focus. Another task's drag keeps the browser's "not allowed".
- Editor tab: `editor` after **Docs**, only while a file is open, label = file name, icon `FileCode`, palette command **Show the open file** (no key: `5` showed Docs before). Address `/w/<id>/editor?file=<path>`; without a file the address opens the terminal. Closing goes back to the tab picked last.
- Desktop app (T-0220): one tab per open file above the editor header, in open order; a file already open is picked, not added. Zed `Tab` cells: file icon, name (small; the folder in xs muted when another open file has the same name), a 6 px `--signal` dot while there is a draft, x (asks first with a draft). The strip wraps to more rows, at most 4, then scrolls. The active tab is selected; closing it picks the tab at its place, else the one before. Each open file keeps its editor (cursor, scroll, undo) while the workspace shows; only the active one reads again, and a tab picked again reads its file. `Mod+W` closes the active file and keeps its draft.
- Editor header (34, T-0425 design A "Breadcrumbs"; editor background, `border.variant` line under it, padding 12 / 10, gap 6, one line). Left: the file icon (14), the folders joined by ` › ` (small, muted, truncates first; none for a file at the root), the name (small, medium weight, never truncates), then, in Source with the caret inside an outline item, a chevron, a `braces` icon (accent) and the shown text of every item around the caret joined by ` › ` (small, muted, truncates; a click opens Go to symbol). Right: Source | Rendered (Markdown), **Wrap long lines**, **Find** (`Mod+F`), **Go to symbol** (`Mod+Shift+O`) as 24 px icon buttons, a divider, `Modified` (2xs, `--signal`) while there is a draft, **Revert** (ghost, asks first), **Save** (primary, `Mod+S`, off without a draft or while the banner shows), a divider, **Close the file** (x; asks first when there is a draft), **Terminals** (only its icon while the header is under 720 px wide).
- Body: `MonacoFile` with `kind="edit"`: the options of the file view, editable, no whole-file marks, the last line break kept, wrap for prose files. Notices instead: "Binary file. Not shown.", "Larger than 1 MB. Not shown.".
- Drafts: an edit is kept per task and path while the page lives (`features/files/file-drafts.ts`), with the version it began on. `beforeunload` asks while one exists. A new text on disk goes into the editor in place when there is no draft.
- Native editor tab (T-0316): the header has **Wrap long lines** (toggle, not kept; hidden in Rendered); Find, Go to line and Go to symbol as in 4.24; sticky scroll headers. A new text from disk drops the undo history, so Undo never edits it back. **Clean on save** (Settings, Editor, group Saving, off by default): Save first trims trailing whitespace and leaves one line break at the end (one undo step), then saves the cleaned text. Annotate with Git Blame as in 4.24, on the file on disk: with a draft the item reads **Annotate with Git Blame (save first)** and is off; an edit keeps the labels where they are.
- Native word marks (T-0445, as PhpStorm's identifier under the caret): in a code view (editor tab, the sides of a diff, JSON tab, Docs source) with nothing selected, the word the caret is in or directly after is marked in every place of the text after 100 ms, also the one at the caret. The word follows the rule of "Select the word at the cursor" (the language's own word chars count) and needs 2 or more chars. Only whole words in the same case match (`foo` does not mark `foobar`, `a_foo` or `Foo`). No marks with the caret in white space or on punctuation. The marks use the colour and the scrollbar markers of the other places of the selected text; they do not keep an auto-hidden scrollbar on screen. With a selection the marks are as before: every other place of the selected text, any case, not only whole words.
- Native editor tab (T-0402):
  - Find bar: toggle **Match whole word** between Match case and Use regular expression (a word edge: a word char, letter, digit or `_`, next to any other char or the text end). A chevron at the left shows the **Replace** row (also `Mod+Alt+F`): a field, **Replace** (Enter in the field: the match, then the next one) and **Replace all** (`Mod+Enter`, one undo step). Both are off with no match or a bad regex. With regex on the text may use `$1`..`$9`, `$0`. The diff's bar has no chevron and no row.
  - Line commands: Join lines `Ctrl+Shift+J` (the break and the next line's indent become one space; none after whitespace or before an empty line), Duplicate up `Alt+Shift+Up`, Go to the matching bracket `Mod+Shift+\`.
  - Status bar (24, border top) under the editor, not for Rendered or a notice; right-aligned, xs muted: `Ln 12, Col 5` (click: Go to line), `(34 selected)` or `(34 selected, 3 lines)`, `Spaces: 4` or `Tabs`, `LF` or `CRLF`, the language or `Plain Text`.
  - Change marks against the last commit in the gutter's strip (floor(0.275 x line height) wide): a bar in `version_control_added` or `version_control_modified`, a triangle in `version_control_deleted` where lines went away. Worked out in the app 300 ms after the last edit (a background thread from 128 KB); the base is read when the tab opens, on a new read and after a save. While the scrollbar shows, the same marks take its left third (at least 2 px high).
  - Tabs: right-click menu **Close**, **Close Others**, **Close to the Right** (both leave tabs with a draft open), separator, **Copy Path**, **Copy Relative Path**, **Reveal in Finder**. `Ctrl+Tab` / `Ctrl+Shift+Tab` (focus in the editor tab) walk the strip and wrap. `Mod+Shift+T` reopens the file closed last (10 kept per task while the app runs; one that cannot be read is skipped).
  - Open a file by name (`Mod+P`, in a workspace): a medium dialog **Open a file**, field "Open a file by name", rows of 28 (file icon, name small, folder xs muted), at most 50, 12 before it scrolls. Every char of the name must be in the path in order; a match in the file name ranks first. `name:120:5` goes to the line and column. Empty field: the open files, then the closed ones. Notes: "Loading files…", "Could not list the files.", "No file matches.", "Type a file name.". The list is `GET /tasks/:id/tree/files`, read once per task and kept until the task's next `workspace.dirty`.
  - Go to File, extended (T-0432, mockup B "Quick Open"): a 600 px dialog with no title bar; field block padding 8 with a 1 px `border_variant` rule under it, field 32 high (text 14) with a 14 px search icon; the list is inset 4 px from the sides and has 4 px above and below; rows of 28 with radius 6 (file icon 14, name 13, folder 12 muted cut with "…", gap 8, padding 0 8); the selected row has `element_selected`, the hovered row `element_hover`. Placeholder "Search files by name". Footer (T-0442): 32 high, padding 0 12, 1 px `border_variant` top rule, `panel_background`; key hints ↑↓ Move, ↵ Open, Esc Close (12 px muted), then at the right "name:line · dir/name · *.rs" in `text_placeholder`; it shows in every state. Matching: camel humps and word starts (`fpr` finds `file_picker_rules.rs`), several words in any order, `*` and `?` wildcards (a pattern on the name, on the path when it has `/`), path parts (`files/pick`). While typing, open files rank before closed ones, closed before the rest, at an equal class; an exact name match is always first. The matched chars of the name are `text_accent`, medium weight; in the folder (a query with `/`, or a match over the whole path) only `text_accent`. Group heads (24 high, padding 0 8, 4 px gap above a head that is not first): the label left, 11 px upper case, medium, muted, and the row count right in `text_placeholder` ("48+" when the list is cut at 50): **RECENTLY OPENED**, then **FILE RESULTS**; a group with no rows has no label; the empty field shows only **recently opened**. Up / Down skip labels. A `truncated` list ends with the muted row "Only the first 200000 files are listed.". **Open a File by Name…** is in the View menu, section 3. Shot: `file-picker-match`.
  - Find in Files and Replace in Files (T-0432, mockup B "Grouped by file"): one popup dialog per window, `DialogSize::Fill`, 960 x 640. Commands `files.find-in-files` (**Find in Files…**, `Mod+Shift+F`) and `files.replace-in-files` (**Replace in Files…**, `Mod+Shift+H`), in the palette, the shortcut sheet (Global), and the View menu, section 3; only in a workspace. **Find in Folder…** in the row menu of a folder in the Files tree opens it with the Directory scope on that folder. Opening it while open focuses the search field. A one-line selection in the focused editor or diff becomes the term; else the last term of the task stays, selected. Top to bottom: title bar (36, **Find in Files** or **Replace in Files**, close button); search field (30 high, search icon, history arrow, toggles **Match case**, **Words**, **Regex** as 24 px icon buttons, an on toggle has `element_selected`) with the count label in a 150 px column at its right; the replace field (Replace mode only, with **Preserve case**, off and disabled while Regex is on); the scope row (**In Project | Directory** segmented control 26 high, a folder field when Directory is on, **File mask** field 260 wide); the result list; the preview (140 high, read-only code view, header 28 with the path); the footer (46, key hints with `Kbd` chips, **Open in Editor**, and in Replace mode **Replace All** as the primary button). Rows are 26 high: a file header (fold arrow, file icon, name semibold, folder muted, **Unsaved** chip, row actions on the selected or hovered row, match count badge) and a match row (line number, line text in mono 12 with every match in `search_match_background`, 400 chars at most, cut with "…"). In Replace mode a row shows the match struck through in the removed-text colour and the replacement in the added-text colour; a dismissed row is struck through at 45 % opacity.
  - Find in Files rules: the search runs 300 ms after the last change of the term, a toggle, the scope or the mask; `Enter` runs it at once; a newer search voids the older answer. The term rules are those of the editor find bar (one shared function; a match may span lines). A bad regex sends nothing: the count label says "Invalid regex" and the field looks invalid. **File mask**: patterns split by `,`, `*` and `?` on the file name, case ignored, `!` excludes (`*.php, !*Test.php`). Directory scope is recursive; a missing folder gives "No such folder.". Skipped with no error: files over 1 000 000 bytes, binary files, files that are not UTF-8, links out of the worktree, `.git`. The file set is that of `Mod+P` (git ignores respected). Caps: 1000 lines ("1000+ matches. Narrow the search."), 10 000 matches per file, 200 000 files ("Only the first 200000 files were searched."), 10 s ("The search took too long. Narrow the search."). Count label: "N matches in M files" ("N+ … M+" when cut), "No results", "Searching…" with the spinner after 200 ms. The preview reads `GET /tasks/:id/file` 100 ms after the selection settles and keeps 8 texts; the empty list shows "Type to search in files." and, while a search runs with no result yet, "Searching…"; a term with no hit shows "No results.". `workspace.dirty` runs the same search again. The search reads the disk: a file with unsaved edits in a tab has the **Unsaved** chip ("This file has unsaved edits. The search read the saved file.") and Replace skips it. History: the last 20 distinct terms, newest first, shared by all tasks, kept while the app runs; `Alt+Down` opens it. The dialog state stays per task until the app quits.
  - Replace in Files rules: replacement text is plain, or with Regex `$0`..`$9` and `${name}`; empty deletes the matches. **Preserve case**: an upper-case match gets the text in upper case, a match with a first upper-case letter gets its first letter upper-case, a lower-case match gets lower case, any other match gets the text as typed. Row actions: **Replace** (`Mod+Shift+1`, the selected row only, no confirm, then the next row), **Replace All in File** (header, no confirm), **Dismiss** (`Delete`, `Cmd+Backspace` on macOS; again to bring back; on a header it covers the file; in Find mode it removes the row until the next search). **Replace All** (`Mod+Alt+Enter`) asks first with `Confirm`: "Replace N matches in M files?", plus "K files with unsaved edits are skipped." and "The list is cut at 1000 lines; all matches in the M files are replaced." when they apply; with a cut list only the files of the list are touched. The daemon refuses a file whose version (sha256) is not the searched one. There is no Undo; the Changes view shows every changed line and can roll back. After it: a toast "Replaced N matches in M files." and a second line "K files changed on disk.", "K files have unsaved edits.", "K files could not be written." (a warning toast when any); the search runs again. While it runs the buttons show the spinner and the fields are read-only.
  - Find in Files keys (dialog): Up / Down (also from the field), Page Up / Page Down, `Enter` or a double click opens the row (a header: at its first match; the dialog closes, the file opens with the match selected and its line in the middle), `Esc` closes, Left / Right fold a group, `Mod+Shift+H` / `Mod+Shift+F` switch Replace mode on / off. Toggles: `Alt+C`, `Alt+W`, `Alt+R` on Windows and Linux; `Cmd+Alt+C` and `Cmd+Alt+R` on macOS (Words has only its button there, as `Cmd+Alt+W` is a global tool key). Shots: `find-in-files`, `find-in-files-empty`, `find-in-files-none`, `replace-in-files`, `replace-in-files-confirm`, `find-in-folder-menu`.
- Go to Declaration or Usages (T-0434, T-0443; editor tab and the working tree's side of the diff; the last commit's side has none): **F12**, **Mod+click** on a name, or the first item of the right-click menu, **Go to Declaration or Usages** (only when the click is on a name; **Show Usages** under it; separator after). The name is the word at the caret or the click (the language's word chars). On a usage: the buffer's own outline answers first (unsaved edits count), then the daemon's symbol index. One answer, or exactly one exact answer (found through the class the syntax names: `$this->`, `Foo::`, `new Foo`, a typed `$x`, an imported class), jumps at once: another file opens in the editor tab. Several answers open the **Choose Declaration** popup under the caret line (no scrim): centred bold title, rows of kind icon, name and muted `(Container …/folder)`. On a declaration: the **usages popup** under the line of the name, its left edge at the start of the name, kept inside the window. Header: bold kind and name, muted folder, status ("N usages", "N+ usages" while it searches or has more), a spinner while it searches. Rows: file icon, short path, line number, the line with the name in bold; the usage the command came from has the **Current** tag. Footer: the full path of the selected row. 100 usages a page; the bold row "more usages" adds the next page. Typing marks the text in every row and selects the next match; no row is hidden. One usage jumps at once; none gives the toast "No usages found for `name`.". A search slower than 300 ms shows the popup with "Searching…" first. **Shift+F12** (**Show usages**) opens the usages of the declaration of a usage. PHP variables: a usage jumps to its first assignment (or parameter, or `use` clause) in the same function; the declaration opens the usages in that function (header "Variable $x"); `$this` leads to the class. PHP property, class constant, enum case, `define` name, `Foo::class` and the path in `require`/`include` strings have targets too. After every jump the target row is centred in the view. While the worktree is still indexed the request waits and one toast says "Indexing the project, the jump follows when it is done."; a newer request drops the older answer. **Mod+hover**: with Mod held, the word under the pointer is underlined (`text_accent`, 1 px) and the pointer is a hand; after 150 ms on the same word a hint shows above the name with a small arrow: the declaration's source line, `$x : Type` for a PHP variable, "N declarations" for several; no hint when there is no target. The hint goes away when Mod is released, the pointer leaves the word, a key is typed, the view scrolls or a click comes. In the diff the same keys and menu item work on a name of a line of the working tree (also on an unchanged line, not on a deleted line of an inline diff); an answer in this file too opens the editor tab at the target (the diff cursor stays). **Mod+T** opens **Go to symbol in workspace**: a dialog like Go to symbol with a search box, asked 100 ms after the last key; rows: file icon, `text`, dim container, dim `path:row`; Enter opens the file at the definition. While the worktree is indexed a muted top row says "Indexing… 42 %". Every jump keeps the place it left (task, file, row, column; 50 per task); **Go back** (`Ctrl+-` on macOS, `Alt+Left` elsewhere) returns there and **Go forward** (`Ctrl+Shift+-`, `Alt+Right`) goes to the target again; a new jump clears forward; a place whose file is gone is skipped.
- Native Markdown view (T-0323): a `.md` or `.markdown` file (any case) has **Source | Rendered** (`Segmented`, icons `FileCode` / `FileMarkdown`) after the path, once its text shows. Source is picked first; the pick is per open file and not kept. Rendered shows the editor's current text (with the draft) as the Docs tab renders it (`MarkdownDoc`); the editor stays alive, so cursor, scroll and undo are kept. In Rendered, **Wrap long lines** and the find bar are hidden; Find, Go to line and Go to symbol switch back to Source first. Save, Revert, the banner and close work in both.
- Native copy (T-0350): the Files tab row menu (right-click, Shift+F10) has **Copy Path** (the full path in the task folder; off while the folder is not known) and **Copy Relative Path** (the worktree path; a folder without a trailing `/`). Each shows the info toast "Copied the path." / "Copied the relative path.". **Reveal in Finder** (icon `external-link`) follows: it selects the file or folder in the system's file manager and never opens a file. It is off for a path that is not on this disk (a deleted file) and while the daemon is not on this machine (a `NATAMUX_URL` host that is not loopback). The tab menu and the Changes row menu have it too. In the rendered Markdown (Docs tab, Rendered mode, stage files, release notes) Mod+C copies the mouse selection as drawn; a right-click opens **Copy** (off without a selection) and **Select All**.
- Docs file types (T-0422): the Docs list shows every plain file of `.natamux-task/`, not only Markdown (a hidden file, a name with a space, a link or a folder stays out). Row icon: the editor's file icon for the name (T-0426). Only Markdown has **Rendered | Source**. Any other text file always shows as source and has **Edit**. An image draws in the view (no Edit). A file with a NUL byte in its first 8000 bytes shows "This file is not text, so it is not shown." (no Edit). An HTML file adds **Open in browser** (quiet button) before Edit while the task has a workspace: it opens the real file in the default browser, so files beside it load; a link or a file that is not `.html` / `.htm` gives the error toast "Could not open <name>.".
- Docs look (T-0426, design A "Flat rows"): each list row is one line of 24 px (28 before T-0445) like a Files tab row (padding 4 / 8, gap 6): the file icon in a 16 px box, the name (UI font, truncates), `edited` (2xs, `--signal`) while the draft changed the text, then the short age (`2h`) or, for an attachment, its size (`544 KB`, `544 KB · download`); muted, small. The list has padding 4 and 1 px between rows; **ATTACHMENTS** is a 24 px title row. The list fills the details panel while it shows Docs, else it is a 208 px column on the left of Docs. The bar of the shown file is the editor header's (34, same paddings and line): file icon, `.natamux-task ›` (or `Attachments ›` and the size for an attached image), the name; then Rendered | Source, Open in browser, a divider, **Edit**; while editing a divider, `Modified` (only once the text changed), **Cancel**, **Save** (`Mod+S`, also while typing in the edit box); last a divider and **Terminals** (only its icon under 720 px). The bar never wraps.
- Banner (under the header, `role="alert"`, xs): "This file changed on disk." with **Reload** (drop the draft) and **Keep mine** (the draft takes the new version; the next save replaces the file). It shows when the draft's version is not the one on disk, also after a save answered 409.

### 4.34 Settings dialog (`features/app/SettingsDialog.tsx`)
- Opened by: the OS menu item **Settings…** of the desktop app (macOS app menu, File menu on Windows and Linux, `CmdOrCtrl+,`), the Account menu, and Mod+, (`app.settings`).
- `Dialog` size `md`, title "Settings", no footer: every change applies at once.
- Sections (xs muted heading, rows of 28 with the label left and the control right):
  - **Appearance**: Theme (`Segmented` System / Light / Dark), UI size (`Segmented`), **Terminal font…** (secondary button; the font dialog takes the place of this one).
  - **Desktop app**, only when the preload gives `getDesktopSettings`: checkboxes **Keep computer awake while agents run** and **Check for updates automatically** (hidden when the app cannot update itself). A failed save puts the tick back and shows an error toast.
  - **Projects**: one row per project with an xs ghost **Settings** button (opens 4.31). No project: "No projects yet" and **Add a project** (opens the projects panel).
- Native app: General, group **Notifications**: **Run a command when a task needs you** after "Notify when a background result arrives": a field (340 px, placeholder `~/bin/needs-me.sh`, on a line under the label) and **Test**. Help "Also when a turn ends or a task is done, and with Notify me off. It gets the task id, state, stage and reason as JSON on stdin, not the title. What your command sends leaves this machine." Saves on Enter and on blur (`view.json` `notifyCommand`). Test saves, runs what is typed with a made-up task, and is busy until the end (10 s at most): toast "The command ran." or "The command failed." with the reason. Test is off with an empty field and in Strict mode, where the row says "Off in Strict mode, which keeps task data on this machine". Until `GET /security` worked, and after it failed (it is tried again every 5 s), the command and Test are off too: "Off until the security settings are read".
- Native app: on macOS, General has the group **Power** between Notifications and Updates, with **Keep the Mac awake** (switch, on; `view.json` `keepAwake`), help "No idle sleep while an agent works, or while the phone page is on and a task needs you. On battery, a closed lid still puts the Mac to sleep." The app holds `/usr/bin/caffeinate -i -w <app pid>` while a task or one of its stages is Running with a sign of life in the last 2 hours (the last update of the task, or the newest activity line of its agents: a task with a stage that waits gets no update from the stage beside it), or while the phone page runs and a task with a workspace needs the user (its state, or quiet). It looks again at each change of the tasks or the settings, and every 60 s for the 2 hours and the phone page (`GET /mobile`). Other systems hide the row.
- Native app (T-0428): the nav has an **Editor** page (tile `braces`, violet) between Appearance and Agents; summary "Font, explorer, code index, saving and languages · changes apply at once". General's summary is "Notifications and updates · changes apply at once". Groups:
  - **Font** (T-0445, first group): **Font size** (− field +, as the terminal's Font size row; 8 to 32, default 13; a wrong size is not saved and the row shows "Pick a size from 8 to 32"; saves on Enter, on blur and on − / +) and **Line height** (segmented **Comfortable** 1.618, the default, | **Standard** 1.3). Kept in `view.json` as `editorFontSize` and `editorLineHeight` (`comfortable` / `standard`); a size out of range in the file goes to the nearest limit, any other bad value to the default. They set `ThemeSettings.buffer_font_size` (times the UI zoom) and `buffer_line_height`, so open editors, diffs and code hints follow at once. A terminal with no font of its own keeps the built-in 13 px.
  - **Explorer** (T-0433): **Show root folder** (switch, on), see 4.33.
  - **Code index** (T-0468): **Code index** (switch, off; `view.json` `codeIndex`, so an update from an older version turns it off), help "Index the code of each project for Go to Definition, usages and symbol search. It uses memory and CPU. Off: lookups stay inside the open file." The app sends the value to the daemon (`PUT /symbols/enabled`) when it connects and when the switch changes, after the file types. While it is off the app asks the daemon for nothing of the index: Go to Declaration or Usages and the Mod+hover hint use the definitions of the open file and the PHP variable rules; with no answer there, and for Show Usages of a name that is not a variable and for **Go to symbol in workspace** (no popup, no dialog), an Info toast says "The code index is off. Turn it on in Settings > Editor." (the hover hint shows no toast). No "Indexing the project…" toast. The diff of the Changes tab follows the same rules.
  - **Saving**: Clean on save (moved from General).
  - **Languages**, as PhpStorm's File Types: **Language** (a select of every file language, by name; opens on PHP) and **Extensions** (a field, placeholder `phpx, inc`, help "Built in: php, phtml, …" of the picked language). The field takes extensions split by commas or spaces, a leading dot and case dropped. It saves on Enter, on blur, and before another language is picked. A wrong entry (`*.inc`, `a/b`, `phpx=php`) is not saved; the row shows "“*.inc”: give the extension only, as phpx". An extension another language had moves to the picked one. The group footnote lists every extra extension, as "Extra: .phpx → PHP", or "No extra extensions yet. Pick a language, then type its extensions." A change applies at once: an open file takes the language its extension has now (colours, the status bar, Go to Definition), and the app sends the extensions to the daemon (`PUT /symbols/types`, also when it connects), so the code index is built with them before the first lookup.
  - Kept in `view.json` as `fileAssociations` (`{"phpx": "PHP"}`), for the whole app. A file with such an extension gets the language's colours (editor, diff) and its file icon (Files tab, tabs, editor header, file picker, Changes, Docs). Icons follow at once; an open editor takes the new language when the file opens again.
- Native app: the **Security** page has a group **Data** between **Mode** and **Rules**, with one row: **Remove workspaces of merged tasks**, a segmented control [Never | 7 days | 14 days | 30 days], Never by default. It saves at once with `PUT /security` (`removeMergedWorkspacesDays` and the mode as it is). Other days, set through the API, show the next longer choice. The help says when a workspace goes and what keeps it. The daemon does the work and shows no dialog or toast; the task's history shows "Workspace removed".
- Native app (T-0474): a **Phone** page (tile `smartphone`, cyan) after Security, before Keyboard shortcuts; summary "Use Natamux from your phone over a private network · changes apply at once". It reads `GET /mobile` and `GET /mobile/devices` when it shows, when the window becomes active and after each action (no daemon event). Groups:
  - **Phone page**: switch (`PUT /mobile {"on": …}`; it shows on only while the page runs, so after Strict or a port clash one click sends `on: true` again), help "Serves a small web page on 127.0.0.1 for your phone." and a status line: "Running on 127.0.0.1:<port>" (success), "Off" (muted) or "Saved as on, but not running" (warning). **Port** (field, 1024 to 65535; else "Use a port from 1024 to 65535." and nothing is sent) and **Allowed host names** (field, names split by commas or spaces; the daemon's 400 message shows under it). Both apply on Enter or blur.
  - **Pair a phone**: **Pair phone** (off while the page is off, tooltip "Turn the phone page on first"); `POST /mobile/pairing` adds a row: "Open https://<first host> on the phone" (or "Open your Tailscale address on the phone"), "Ends in N min · works once", the code (20 px mono) and **Copy**. While it shows, `GET /mobile/devices` every 3 s; the code hides when a phone pairs (toast "Paired <name>."), its time ends, or the page leaves the screen (another page, search results, Settings closed).
  - **Paired phones**: a row per phone (name on one line, controls escaped), help "Paired <age> · last seen <age>", **Revoke** (confirm "Revoke <name>?", "The phone signs out on its next request.", then toast "Revoked <name>."). None: "No phone is paired.".
  - **Set up**: "Give the phone an HTTPS address with Tailscale, then pair:", the `tailscale serve --bg --https=443 http://127.0.0.1:<port>` command (mono) and **Copy** (toast "Copied the command.").
  - Strict mode: warning alert "Off in Strict mode" ("Strict mode keeps task data on the Mac, so the phone page cannot run."); the switch, the fields and Pair phone are off and leave the Tab ring; Revoke still works. A failed read: warning alert "Could not read the phone settings" with **Retry**; 404 says "This daemon has no phone page. Update Natamux.".
- Phone page, the open task (`natamux-daemon/src/mobile/page/`):
  - An unsent reply is kept per task and terminal, and a Send back reason per task and stage, in the page's memory only. Opening another task or terminal shows its own text. A text whose terminal closed moves to the terminal now on screen, with the hold note and **Send to <terminal>**.
  - A reply typed for another question than the one the terminal on screen waits for now shows with the hold note "The question changed. Your text is kept." and **Use it for this question**; Send is off until that or an edit. Nothing is sent by the button.
  - An open task that becomes Done or Cancelled keeps its view: the state word is **Done** or **Cancelled**, the summary shows, the lines last read stay, there are no answer chips and no approval bar, and the field is read-only with "This task is done. Nothing can be sent." A task that is deleted or loses its workspace goes back to the list.
  - **Stop**: a round 40px button (44px hit area, `err` on `err-bg`, a filled square) between the reply field and Send, only while the terminal on screen has `stop: true` (a working Codex). A tap opens a sheet: "Stop <terminal>?", "Codex ends its turn now. The changes it made stay.", **Stop** (`err`) and **Cancel**. After it the button spins and is off until the daemon no longer offers the stop. After 10 s without that it comes back, with the note "Codex is still working. Try again, or stop it on your Mac.". A turn that ended before the tap closes the sheet with "Codex is not working here now. Nothing was sent.".
- Phone page, **This phone** sheet: under Appearance, a row with **Alert me when a task waits** and a switch (as in New task), off by default, and under it one line that says what it does or what went wrong. Texts: "One alert when a task has waited 3 minutes. The push service of this browser sees when, never which task."; without Web Push the switch is off and disabled, with "This browser cannot show alerts. On an iPhone, add this page to the home screen and open it from there."; "Alerts of this page are blocked. Allow them in the settings of this phone."; "Can't reach your Mac, so alerts stay off. Try again."; "The alerts could not be changed. Try again."; or the daemon's own sentence. A tap keeps the sheet open. The notification is "A task needs you", "Open Natamux to answer."; a tap goes to the open page or opens it.
- Phone page, header of an open task: under the meta row, a pull request chip when the task has one (28px pill, 44px hit area): `PR #851, checks failed` (`checks passed`, `checks running`; `PR #851 open` with no checks, `PR #851 draft, checks failed`, `PR #851 merged`, `PR #851 closed`, `PR #851` before GitHub was asked). Background and text by the checks: err, ok, warn, else `card-2`. With an https address it is a link that opens a new tab, marked `↗`; else plain text. Not in the list rows.
- Phone page, Files tab of an open task: under **Stage files**, the section **Changes** with the files of the Whole branch scope, by path. The totals stand beside the heading (`12 files +340 −80`). A row, at least 44px and not a button, has a 30px status letter (M warn, A and U ok, D and C err, R info; its word is the accessible name), the path in mono, which wraps, with `from <old path>` under a rename, and `+n` (ok) and `−n` (err); a zero or unknown count is left out. In place of rows: "Loading...", "No changed files yet", the daemon's own sentence for a 409, or "Could not load the changed files. Retrying.". The daemon sends at most 500 files; then the last line is "N more on the Mac". Read when the tab opens and with each list poll while it shows, never on the Terminal tab.

---------------------------------------------------------------------

## 5. Interaction

### 5.1 Keyboard map

Rules:
- Chords use `Mod`. Single keys work only when focus is not in a text field, a terminal or Monaco.
- Inside a terminal on Windows, Ctrl+letter belongs to the shell (Ctrl+K kill line, Ctrl+B back, Ctrl+J newline). There, only these reach the app: F1 (palette), F6 / Shift+F6 (leave the terminal), Ctrl+Shift+chords listed below. On macOS, Cmd chords never reach the shell, so Mod+K/J/B work everywhere. xterm gets `attachCustomKeyEventHandler` that returns false for these keys.
- Every shortcut is listed in `lib/commands/` and shown in tooltips, menus, the palette and the `?` sheet.

| Group | Key | Action |
|---|---|---|
| Global | Mod+K, F1 | Command palette |
| | Mod+, | Settings dialog. The desktop app's OS menu item has the same accelerator |
| | Mod+J | Jump palette. Inside a terminal on Windows, Ctrl+J is the shell's and Ctrl+Shift+J opens Chrome DevTools, so use F1 there (the palette's empty state lists needs-you and recent workspaces first) |
| | Mod+B | Toggle sidebar (drawer on small screens) |
| | Mod+Alt+B | Toggle details |
| | F6 / Shift+F6 | Focus next / previous part: sidebar, main, details, status bar |
| | Mod+Enter | Submit the current form (dialog, commit, comment, edit) |
| | Mod+, | Settings (later; until then the account menu) |
| | Esc | Close the top layer: tooltip > menu > palette > dialog > sheet/drawer. Else in a field: clear, then blur. Else in a workspace: back to All tasks |
| Single keys | `?` | Shortcut sheet |
| | `/` | Focus the sidebar filter |
| | `c` | Start a task |
| | `n` | New task (focus the backlog field) |
| | `j` / `k`, Down / Up | Move selection in the focused list |
| | Enter | Open the selected task (workspace, or the no-workspace view) |
| | `i` | Show / hide details of the selected task |
| | `e` | Edit the selected task in details |
| | `a` / `r` | Approve / Request changes (review state only; existing) |
| | `1` `2` `3` `4` | Workspace tabs: Terminal, Changes, History, Docs |
| | `[` / `]` | Previous / next changed file (Changes tab) |
| | `R` (Shift+r) | Refresh changes / history |
| Lists and trees | Home / End | First / last |
| | Left / Right | Collapse / expand group (tree) |
| | F2 | Rename workspace |
| | Shift+F10, ContextMenu | Row menu |
| | Delete | Remove workspace (asks) |
| | Alt+Up / Alt+Down | Move the focused stage in the stage list of Project settings |
| | type letters | Jump to a row by title |
| Panes | Mod+Shift+Enter | Maximize / restore the task's terminals (Agents grid: the focused pane) |
| | Ctrl+Shift+` | New terminal (works inside a terminal on both OSes) |
| | Mod+F (in a pane, P2, needs `@xterm/addon-search`) | Find in scrollback. macOS: `Cmd+F` only (`Cmd+Shift+F` is Find in Files). Windows and Linux: `Ctrl+Shift+F` (the shell owns `Ctrl+F`) |
| Diff | `[` `]` | Previous / next file |
| | Shift+V | Mark the shown file as viewed, or take the mark away |
| | F7 or Alt+F5 / Shift+F7 or Shift+Alt+F5 | Next / previous change (F7 as PhpStorm, T-0445); pressed twice at the last / first change, the next / previous file (T-0448) |
| | Mod+Shift+A (Changes tab, Docs Source view) | Comment on the current line or the selection for the agent |
| | Mod+Enter (in the comment box) | Add comment |
| | Mod+Alt+Enter (Changes tab) | Send N comments to the agent |
| | Mod+Alt+Z | Roll back the shown file |
| | Mod+Z (in the diff's editors) | Undo the last revert arrow |
| | Mod+' (inline diff, native) | Collapse or expand the change at the cursor |
| Editor (native: diff, editor tab, Docs edit) | Mod+F | Find in the file (diff and editor tab) |
| | Ctrl+G | Go to line (diff and editor tab) |
| | Mod+Shift+O | Go to symbol (diff and editor tab) |
| | F12 | Go to declaration or usages (editor tab and the diff; also Mod+click and the right-click item) |
| | Shift+F12 | Show usages (editor tab and the diff; also the right-click item) |
| | Mod+T | Go to symbol in the project (editor tab) |
| | Ctrl+- / Ctrl+Shift+- (macOS), Alt+Left / Alt+Right (other) | Go back / forward after a jump (editor tab) |
| | Mod+D | Select the word at the cursor |
| | Ctrl+Shift+Up / Ctrl+Shift+Down | Expand / shrink the selection to the syntax node |
| | Alt+Up / Alt+Down, Alt+Shift+Down / Alt+Shift+Up | Move the line up / down, duplicate it down / up |
| | Ctrl+Shift+J, Mod+Shift+\\ | Join the lines, go to the matching bracket |
| | Mod+Alt+F, Ctrl+H on Windows and Linux (editor tab) | Replace in the file |
| | Mod+Shift+F, Mod+Shift+H | Find in Files, Replace in Files. On Windows and Linux not from a focused terminal (`Ctrl+Shift+F` finds in it); the palette and the menu always work |
| | Mod+Shift+1, Mod+Alt+Enter, Delete, Alt+Down (in the dialog) | Replace the row, Replace All, dismiss the row, search history |
| | Mod+P, Mod+Shift+T | Open a file by name, reopen the closed file |
| | Ctrl+Tab / Ctrl+Shift+Tab (editor tab) | Next / previous file tab |
| | F4 (Changes tab) | Open the shown file in the editor |
| | Mod+Shift+K, Mod+/ | Delete the line, comment the lines |
| Palette | Up/Down, Enter, Shift+Enter, Alt+1..9, Tab, Esc | see 4.17 |

`b`, `g`, `p`, `x` are left free on purpose for later (board drag, go-to sequences, pin).

### 5.2 Focus rules
- One visible focus style: 2px `--focus` outline, offset 1px on buttons/controls; inset (`-2px`) on rows, cells and anything inside a scroll container that clips. Inputs use the 1px border+outline in 4.3.
- Tab order follows the visual order: title bar, sidebar (filter, nav, tree as one stop), main, details, status bar. A "Skip to main content" link is the first tab stop (visible on focus, top-left, `bg-popover`, `--shadow-1`) (RA-23).
- Each toolbar, tab list, segmented control, list and tree is ONE tab stop; arrows move inside (roving tabindex).
- Opening a layer moves focus into it (first field, first menu item, palette input). Closing returns focus to the opener. If the opener is gone (row removed), focus goes to the list container.
- After create: focus goes where the new thing is (started task: Terminal 1 terminal; added task: its row; subtask: stays in the subtask field).
- Selection in a list follows focus. The workspace open in main is "current" (aria-current) and is separate from selection.
- Terminal keeps all keys except those in 5.1; F6 always gets out.
- Native app: when a task ends or its workspace goes while its terminal has the focus, or while a layer over that terminal is open, the focus goes to the workspace view. The chords work there, and the single keys do not until a click or a chord moves the focus.
- Native app: when any other view with the focus goes (an edit box that closes, the opener of a layer), the focus goes to the workspace view too. Exceptions: the answer box of a question gives it to the details panel; while a dialog is open, the focus goes to the top dialog, so Tab stays inside it and Esc closes it, not the view behind. A terminal that lost the focus because its shell was replaced or ended, or because another view covered it, gets it back when the terminals show; if its pane is gone, the next pane takes it, else the last one.
- Native app: opening the open task again, in any state, while Changes, Docs or a file covers its terminals shows the terminals and focuses one. The question count of a card is no such opening: main stays, and the answer box of the oldest question opens with the focus. Typed text is never dropped: each question keeps its own until it is sent or cancelled, also while the box of another question or parent is open, and a question of that parent with typed text opens before the oldest one. When the terminals show already, the focus stays where it is.

### 5.3 Hover, active, selected
- Hover: bg-hover (5% / 4%), 120ms. Ghost controls also change text muted to ink. No movement, no shadow, no underline except links and link-style task titles.
- Pressed: bg-active (8% / 7%), 80ms.
- Selected, list not focused: bg-selected. Selected, list focused: bg-selection-active. Current workspace: bg-selected + inset line-strong hairline.
- `cursor: pointer` on every enabled button, link, row, chip and tab (one base rule; Tailwind preflight sets `default`, RA-27). `cursor: not-allowed` on `aria-disabled`.
- Hover-revealed controls must also appear on `:focus-within` and on coarse pointers, and must not shift layout (they swap with existing meta).

### 5.4 What opens where

| Action | Result |
|---|---|
| Click a workspace row (sidebar, jump palette) | Opens the workspace in main. Tab: Terminal when running/idle/needs-input; otherwise the last tab used for THAT workspace; Terminal for a new one (WS-18). Details keep their per-task open state; never opened or closed, they open where they dock (see Details in 3.1). |
| Open a row of Find in Files (Enter, double click, **Open in Editor**) | The dialog closes; the file opens in an editor tab with the match selected and its line in the middle. The dialog's state stays for the task. |
| Click a table row / board card | Selects it and opens details (dock or sheet by 3.2). |
| Double-click a row / Enter | Opens the workspace; for a task without one, the No-workspace view in main with [Create workspace] and [Start agent] (WS-23). |
| Shift+Enter in palette, "Add to Agents" in row menu | Adds the task's Terminal 1 to the Agents grid. |
| Agents pane title | Opens that workspace (Terminal tab). |
| Start a task (dialog) | Closes the dialog as soon as the task is made, opens it on Terminal and toasts "T-0021 is being prepared." While the daemon makes the worktree, the main area shows a 16px spinner, "Preparing workspace" and the step ("Fetching the newest commits of the base branch…" / "Checking out the files…", or "Downloading missing git objects again… This can take some minutes." when the repository lost the files of the start), with no buttons. The spinner shows from the daemon's answer, also when its first step event comes later. Then the terminal opens and a toast says "T-0021 is ready in natamux/t-0021-...". A failure toasts "T-0021: workspace failed. <git error>", the log shows "Workspace failed", and the No-workspace view offers [Create workspace] again (WS-23). With "Create a worktree" unchecked (checked by default; unchecked hides "Branch from" and "Branch"), the task works in the project folder on the branch checked out there (footer note "Main checkout on main"): no worktree, no new branch, the chosen agent starts at once and the toast says "T-0021 is started in the main checkout." A second open task in the same main checkout is refused with the daemon's error. For such a task, Remove workspace reads "Detach from checkout": the folder, its changes and its branch stay. A detached task shows "Detached from the main checkout." with no Create workspace. |
| Create workspace (details) | Opens the new workspace on Terminal once the daemon made it (WS-23). [Create workspace] and [Start agent] of the No-workspace view show the "Preparing workspace" spinner at once instead of the buttons; a refusal brings the buttons back with the error toast. |
| PR link | New browser tab (`ExternalLink` icon 12 after the text). |
| System notification click | Focuses the window and opens that workspace. |
| Destructive actions (remove workspace, remove finished workspaces, cancel task, delete task, close a busy terminal, keep one try, sign out) | Confirm dialog that says what is deleted and what is kept; Cancel focused. |
| Quit in the native app (Mod+Q, the Quit menu item, `app.quit`, the window's close button) | Confirm dialog, Cancel focused (T-0284). No unsaved drafts: "Quit Natamux?" / "Every agent and terminal stops. They come back the next time you open Natamux." Unsaved drafts: "Quit and drop your changes?" / "These edits are not saved. Quitting drops them." and the drafts as rows. Main button "Quit". A bench or IME check run asks only for drafts; a quit with no window open quits at once. |
| Restart to Update in the native app | The same confirm, only when an update is ready and a task is running or a draft is not saved (with no ready update, only the toast that says so); main button "Restart now". Tasks as rows (id, title): the task or a parallel stage is Running, or it waits for background work. "Restart to update?" / "These tasks are running. Restarting stops their agents, and a turn that is cut off does not go on by itself." With unsaved drafts: "Restart and drop your changes?", the drafts first in the rows. |

### 5.5 Deep links (WS-22)
Routes (history API, no router package, `lib/route.ts`): `/` all tasks, `/board`, `/agents`, `/t/T-0018` (details open), `/w/T-0018/terminal|changes|history`, `/w/T-0018/changes?file=src/a.ts`. Back/forward work; reload restores the view; the daemon serves `index.html` for these paths.

### 5.6 Live updates without jumps
- Rows never reorder under the pointer or right after keyboard moves (4.25).
- Reserved space for anything that appears later (activity line uses a fixed 16px slot only for running rows; banners push content; not on a phone the reason and actions of a waiting stage sit in the stage card of the details, a column of its own, so a state change never resizes the terminals).
- Counts animate nothing; they just change.

### 5.7 Time format (WS-32)
One helper in `lib/tasks.ts`: `formatAge(date, now, 'short' | 'long')`. Short (rows, tables): `now`, `4m`, `3h`, `2d`, then `Oct 3`. Long (sentences, details): `just now`, `4m ago`, `3h ago`, `2d ago`, `Oct 3`. Exact local date-time in a tooltip everywhere.

---------------------------------------------------------------------

## 6. Accessibility rules

1. Contrast: all text >= 4.5:1, large text (>= 18.66px bold / 24px) >= 3:1, focus ring and state glyphs >= 3:1 against their background. Every pair in section 2.3 lists its ratio; any new color needs one.
2. Never color alone: every state has a glyph shape and a text label (sr-only in dense places, tooltip on hover). Diff lines have `+`/`-` gutter markers. Needs-you has text ("2 need you"), not only amber.
3. Keyboard: everything reachable and operable; no keyboard trap except modal dialogs (which trap on purpose and close with Esc); terminal has F6 out.
4. Focus visible everywhere (5.2). Never `outline: none` without a replacement.
5. Landmarks: `header` (title bar), `nav` (sidebar), `main`, `aside` (details), `footer` (status bar). One `h1` (the current view title, visually the view header), `h2` for sections.
6. Names: every icon-only control has `aria-label`; toggles use `aria-pressed`; disclosures `aria-expanded`; current workspace `aria-current="true"`; sorted column `aria-sort`; tabs/radios/listbox/menu use their ARIA roles; segmented options say the option, not the state.
7. Live regions: toasts (`status`/`alert`), needs-you count changes announced politely ("T-0008 needs input"), connection state. Do not announce every terminal line.
8. Modals: `aria-modal`, `inert` on the rest, focus trap, return focus.
9. Targets: >= 24x24 everywhere (WCAG 2.2 target size minimum), >= 40 on coarse pointers.
10. Zoom and text size: layouts survive 200% browser zoom and the UI size setting; no fixed px heights on text containers except the listed chrome heights.
11. Motion: respect `prefers-reduced-motion`; nothing flashes more than 3 times per second.
12. `prefers-contrast: more`: turn on `--contrast-border`, use `--muted` for control borders.
13. `prefers-color-scheme`: first visit follows the OS; the user choice (System / Light / Dark) is stored.
14. Language: `lang="en"`; plain words; no emoji as content.
15. Screen reader names for rows read as one sentence: "Fix token refresh race, Needs input, T-0008, 34 minutes".
16. Terminal: xterm `screenReaderMode` follows a setting (off by default); Monaco diff keeps its accessible diff viewer (F7).

---------------------------------------------------------------------

## 7. Gap analysis

### 7.1 Where Natamux will be better

| Area | Orca | VS Code | Natamux target |
|---|---|---|---|
| Who needs me | `?` glyph on the row, jump palette ranks needs-you first | not a concept | Needs-you count in title bar + status bar + document title + notifications, attention cards in the tree, AND the agent's question as text in a banner with Answer / Resume (WS-08) |
| Task model | worktrees with optional linked issues | none | tasks are first class: 9 states, table and board, dependencies, subtasks, tries; workspace is one view of a task |
| Stability | live lists | static lists | stable sort, frozen palette order, no reorder under the pointer, no layout shift (5.6) |
| Responsive | desktop only; status bar condenses; mobile is a separate app | shrinks parts to minimums, then clips and scrolls the window under ~800px | one app from 390 to 2560 with drawer, sheet and page modes, container-query tables, stacked panes (3.2) |
| Contrast | contrast treated as a requirement in places | WCAG for webviews; HC themes | every text pair measured and >= 4.5 in both themes; `prefers-contrast` support; glyph shapes per state |
| Keyboard | rich keymap, remappable | the reference | VS Code-grade model (one tab stop per widget, F6 parts, palette has every command) plus single-key task actions, and an explicit terminal-safe key policy for Windows |
| Light theme | supported (source only) | first class | first class; terminal and diff follow it |
| Plain words | good STYLEGUIDE | good | written copy rules and fixed copy for every empty/error state (4.19) |

### 7.2 What Natamux must still match

| Area | Reference behavior | Where in this spec |
|---|---|---|
| Density and type | 11-13px working sizes, weight for hierarchy | 2.2 |
| Quiet chrome | neutral surfaces, color for state | 1, 2.3 |
| Command palette | top-center, ~600px, kbd chips, groups, recents, create fallback | 4.17 |
| Jump palette | needs-you first, frozen order, digit jump, create row | 4.17 |
| Panes | splits, maximize as a per-task mode kept until restore and across restarts, sizes saved per workspace, each workspace owns its layout | 4.23; per-workspace pane layout saved in `view-store` (P1) |
| Terminal quality | themed palette, min contrast, scrollback search, links, scroll to bottom | 2.3, 4.23 (search and links need two xterm addons; ask owner) |
| Diff quality | themed Monaco, hide unchanged, wrap, hunk nav, per-line comments to the agent | 4.24 |
| Create flow | short dialog, Mod+Enter, closes at once, progress in context | 4.14, 5.4 |
| Status bar | information only, measured condensation | 4.28, 3.2 |
| Tooltips | named icon buttons with shortcuts, consistent delay | 4.16 |
| Floating surfaces | one recipe, three elevation levels | 2.6 |
| Settings | theme, UI size, density later | 4.28 account menu; full settings page later |

Not matched on purpose (for now): embedded browser, image diff, SSH, plugins. Usage per task is built (4.25, 4.27); account limits and plan meters are not. The web files explorer opens one file at a time; the desktop app opens each file in its own tab (4.33).

---------------------------------------------------------------------

## 8. Backlog

Five PRs, in order. Each PR is pushed once when complete (CI minutes are short, see memory note). Each item: id, priority, audit ids, files, exact change. Paths are under `packages/web/src/` unless they start with `packages/`.

No new npm package is needed for PR 1-5. Two optional items need the owner's OK first: `@xterm/addon-search` (find in terminal) and `@xterm/addon-web-links` (clickable links) — both P2, item W-19.

### PR 1 — Foundation: tokens, theme, primitives

| Id | Pri | Fixes | Files | Change |
|---|---|---|---|---|
| F-01 | P0 | RA-10, RA-11, RA-12, RA-14, RA-15, RA-16, NAV-30 | `styles.css` | Replace `:root` and `[data-theme="dark"]` values with section 2.3 (surfaces, text, lines, states, signal, diff, tooltip, scroll, scrim, skeleton). Add new variables (`--shell`, `--popover`, `--input`, `--ink-2`, `--placeholder`, `--faint`, `--link`, `--control`, `--control-hover`, `--contrast-border`, `--active`, `--selection-active`, `--focus`, `--accent-hover`, `--accent-fg`, `--danger-text`, `--signal-line`, `--add-bg`, `--remove-bg`, `--add-word`, `--remove-word`, `--modified`, `--badge`, `--tooltip-bg`, `--tooltip-fg`, `--skeleton`, `--scrim`, `--shadow-1`, `--shadow-2`, `--z-*`, `--dur-*`, `--ease-*`) and their `--color-*` mappings in `@theme inline`. Replace all 9 state chip pairs per theme. Add `@media (prefers-contrast: more)` block. |
| F-02 | P1 | RA-19, RA-20, RA-22, RA-18 (part) | `styles.css`, components using `gap-[0.4rem]`/`0.4rem` (`.state-chip`) | Add the type scale (`--text-2xs` ... `--text-xl` with line heights) and `--breakpoint-2xl: 90rem`; body uses `--text-sm`; `.state-chip` gap 6px; `.lucide { stroke-width: 1.75 }`; `html { font-size: calc(16px * var(--ui-zoom, 1)) }`. Delete the `running-pulse` keyframes and their uses (chips and dots stop pulsing; the sidebar glyph spinner is the only running motion). |
| F-03 | P0 | WS-01, RA-17 | `lib/theme.ts`, `features/files/monaco-setup.ts`, `features/git/MonacoDiff.tsx`, `main.tsx` | Theme becomes `'system' \| 'light' \| 'dark'`; `resolvedTheme()` uses `prefers-color-scheme` only for `system`; first visit = system. Export `useResolvedTheme()` (zustand or `useSyncExternalStore` on a `MutationObserver` of `data-theme`). MonacoDiff picks `natamux-dark/light` from the resolved APP theme and re-themes on change (today it reads the OS scheme, which is why the diff is white in a dark app). Define both Monaco themes with the colors in 2.3. |
| F-04 | P1 | WS-11, RA-17 | `features/terminals/TerminalView.tsx`, new `features/terminals/terminal-theme.ts` | Full ANSI `ITheme` per theme from 2.3, `minimumContrastRatio: 4.5`, `lineHeight: 1.3`, font size `13 * zoom`; re-apply `terminal.options.theme` when the resolved theme changes. |
| F-05 | P0 | NAV-01, RA-25, NAV-29 (close button) | `components/ui/Dialog.tsx` | Focus trap (Tab/Shift+Tab wrap over focusable elements), `inert` on `#root` while open (dialog portals to `body`), sizes `sm/md/lg` (400/520/640), radius 12, `--shadow-2`, scrim token, close button 28 with 16 icon, footer kbd on primary, Mod+Enter submits (`onSubmit` prop), destructive `ConfirmDialog` focuses Cancel, bottom sheet under 768. |
| F-06 | P1 | RA-24, WS-26, NAV-22 | `styles.css`, `features/app/Dashboard.tsx` (search label), `ui/styles.ts` | One focus style: `:focus-visible { outline: 2px solid var(--focus); outline-offset: 1px }`; `.focus-inset` utility (`outline-offset: -2px`); remove the `input:focus-visible` box-shadow rule; field wrappers use `:focus-within` border+outline; inner inputs `outline: none`. Table/Board toggle gets names "Table" / "Board" (moved to Segmented in F-10). |
| F-07 | P1 | RA-21, NAV-10, RA-13 | `ui/styles.ts`, `ui/Select.tsx`, new `ui/Button.tsx`, `ui/IconButton.tsx`, `features/workspaces/ChangesView.tsx`, `TerminalView.tsx`, `TaskEditForm.tsx`, `Dashboard.tsx` | Button sizes xs/sm/md = 24/28/32, variants incl. `link`; `IconButton` (28/24, required `label`, optional `shortcut`, sets tooltip attributes, `aria-pressed` support); `aria-disabled` + `disabledReason` prop. Select sizes 28/32 and used everywhere (replace the native-styled priority select in `TaskEditForm`). Remove ad-hoc `toolButton`, `primaryButton`, `footerButton`, local `iconButton`, `navButton` strings. Add task button: `aria-disabled` with reason "Type a title first"; the dialog footer shows the same reason while Add is off. |
| F-08 | P1 | RA-32, WS-27, NAV-19 (tooltip), WS-12 (tooltip) | new `ui/Tooltip.tsx`, `Dashboard.tsx` (mount), every component with `title=` (`WorkspaceList`, `WorkspaceRow`, `Menu`, `TerminalPane`, `AgentPanes`, `ChangesView`, `TaskTable`, `TaskDetail`, `StatusGlyph`, `MonacoDiff`, `TerminalView`, `Dashboard`) | Global delegated tooltip layer per 4.16 (`data-tip`, `data-tip-kbd`, `data-tip-side`, `data-tip-overflow`). Replace all `title=` attributes (keep `title` only on `<abbr>`/iframes if any). |
| F-09 | P1 | — (base for all shortcut display) | new `lib/keys.ts`, new `ui/Kbd.tsx`, `ui/styles.ts` (`kbd`) | `isMac()`, `formatShortcut('Mod+Shift+Enter')` -> `⇧⌘↵` / `Ctrl+Shift+Enter`; Kbd component per 4.11. |
| F-10 | P1 | NAV-22, WS-03 (control part) | new `ui/Segmented.tsx`, new `ui/Tabs.tsx` | Components per 4.6 and 4.7 with roving keys. |
| F-11 | P1 | NAV-13 | `ui/Menu.tsx` | Item union with `separator` and `label`; `shortcut` column; flip-above positioning that never covers the trigger; Home/End/type-ahead; Up-arrow opens at last item; Tab closes; export `openContextMenu(event, items)` for right-click and Shift+F10. |
| F-12 | P1 | NAV-20 | `ui/Toaster.tsx`, `lib/toasts.ts` | Position 16 right / 40 bottom, width 360, max 3, actions array, pause on hover/focus, error-with-action persists, error 10s, info 5s, icon 16, `--shadow-1`, full-width under 768. |
| F-13 | P1 | RA-29 (part), RA-30 (base) | new `ui/Skeleton.tsx`, new `ui/EmptyState.tsx` | Components per 4.19 and 4.20 with 200ms delay / 300ms minimum hook `useDelayedFlag`. |
| F-14 | P2 | RA-27 | `styles.css` | `button:not(:disabled), [role="tab"], [role="menuitem"], a, summary { cursor: pointer }`; `[aria-disabled="true"] { cursor: not-allowed }`. |
| F-15 | P1 | WS-33, WS-35 | `components/StatusGlyph.tsx` | Glyph map per 4.10 (needs-input `CircleQuestionMark`, blocked `CirclePause`, failed `CircleX`, cancelled `CircleSlash`), reduced-motion glyph `CircleEllipsis`, draft uses `--chip-fg` (now 7.2:1). Label via tooltip attributes, not `title`. |

### PR 2 — App shell and responsive layout

| Id | Pri | Fixes | Files | Change |
|---|---|---|---|---|
| S-01 | P0 | NAV-02, RA-01, WS-07 | new `hooks/useLayoutMode.ts`, `features/app/Dashboard.tsx` (split into new `features/app/AppShell.tsx`), `lib/view-store/` | Shell per 3.1. `useLayoutMode` with 768/1024/1280 and the "details dock only if main >= 640" rule. Sidebar modes docked / drawer (300, scrim, focus trap while open, closes on navigation). View store gets `sidebarOpen` (persisted) and `drawerOpen`. |
| S-02 | P0 | RA-02, WS-16 | `features/tasks/TaskDetail.tsx`, `AppShell.tsx`, `lib/view-store/` | Details modes docked / sheet / page (3.2). Sheet: fixed right, `--shadow-2`, slide 200ms, Esc closes, focus moves in and back. Page (< 768): replaces main with Back. Open state per task id: `detailOpenByTask: Record<string, boolean>` persisted; default closed for workspaces, open for table selection. Auto-close when the Changes tab opens and main < 900. |
| S-03 | P0 | RA-03 | `features/terminals/AgentPanes.tsx`, `features/terminals/ShellPanes.tsx`, `lib/panes.ts` | Grid `repeat(auto-fill, minmax(320px, 1fr))` when layout is Auto; < 768 one column with `min-height: 60vh` per pane (agents) or a pane switcher (terminals). |
| S-04 | P1 | (enables principle 1), NAV-19 | new `features/app/TitleBar.tsx`, `AppShell.tsx` | Title bar per 3.1: sidebar toggle, wordmark, breadcrumb, command center button (until PR 5 it focuses the filter field), needs-you pill, Start a task, details toggle; Electron gutters via `data-shell`/`data-platform` attributes (set nothing in the browser); `data-window` inactive dimming hook. Move "Natamux" and "Start a task" out of the sidebar header. |
| S-05 | P1 | NAV-19, RA-04, WS-34 | new `features/app/StatusBar.tsx`, `Dashboard.tsx` (remove footer) | Status bar per 4.28: 28px, priority-based condensation (ResizeObserver) with "..." overflow menu, never wraps; remove the hint text; Keyboard button; account menu with Theme (System/Light/Dark), UI size, Sign out with confirm (browser only, hidden in the desktop app); blocked notifications tooltip. Hidden < 768 (items go to the drawer footer). |
| S-06 | P1 | NAV-16 | `Dashboard.tsx` / new `features/sidebar/Sidebar.tsx`, `WorkspaceList.tsx` | Sidebar structure per 3.1: only the tree scrolls; "Workspaces" header sticky; 12px bottom padding. Filter field uses `SearchField`. |
| S-07 | P1 | RA-09 | `styles.css`, `ui/styles.ts` | `@media (pointer: coarse)`: `--control-h: 40px`, rows 48, workspace row 56, icon hit 40; hover-only controls visible; resize handles hidden. Control classes read `--control-h`. |
| S-08 | P1 | RA-23 | `AppShell.tsx`, `styles.css` | "Skip to main content" link; landmarks (`header`, `nav`, `main#main`, `aside`, `footer`); F6 / Shift+F6 part cycling (also from xterm via custom key handler). |
| S-09 | P1 | RA-18 | `lib/theme.ts` (or new `lib/ui-size.ts`), account menu | UI size setting Compact/Default/Large -> `--ui-zoom` 0.92/1/1.077 on `html`, stored `natamux.ui-size`; xterm and Monaco font sizes follow. |
| S-10 | P2 | RA-08 | `TaskTable.tsx` | At >= 1920 the Task column absorbs extra width (`width: 100%` on that column only). |

### PR 3 — Workspace: header, terminal, diff, agents

| Id | Pri | Fixes | Files | Change |
|---|---|---|---|---|
| W-01 | P0 | WS-02 | `features/workspaces/ChangesView.tsx`, `MonacoDiff.tsx` | For status A/U/D: render a read-only single editor with whole-file add/remove decorations and a "New file"/"Deleted" badge, not a diff against an empty string. `lightbulb` off. Trim the trailing empty line artifact. |
| W-02 | P0 | WS-03, WS-04, WS-15, WS-25 (diff part) | `ChangesView.tsx`, `MonacoDiff.tsx` | Diff chrome per 4.24: resizable file panel (`useStoredWidth('natamux.files-width', 260, 200, 420)`), file picker under 720, diff toolbar with Segmented [Side by side \| Inline] (labels are options; Side by side disabled under 720 with reason), Wrap toggle, prev/next file; Monaco `flex-1 min-h-0` (drop `h-[70vh]`), options per 4.24; comment box docked at the bottom; commit box docked at the bottom of the file panel. |
| W-03 | P0 | WS-05, RA-07, WS-27 | `ChangesView.tsx`, `lib/api/` (if ahead count is not on `Task`), `packages/daemon/src/git/` + `server.ts` (only if needed) | Workspace header per 4.29: 44px single row, branch chip with middle truncation + copy + tooltip; Push shows ahead count and is `aria-disabled` with reason when 0 ahead / no branch; Create PR `aria-disabled` with "Push first" when nothing is pushed, nowrap, "Open PR" under 900 main, "..." menu under 768. If the ahead count is not available, add `ahead` to the diff-stats or changes API (daemon `git rev-list --count base..branch`). |
| W-04 | P0 | WS-06 | `packages/daemon/src/terminals/terminal-service.ts`, `packages/daemon/src/terminals/__tests__/terminal-service.test.ts`, `features/terminals/ShellPanes.tsx` | `closeOne` removes the session from the map at once and kills the PTY (SIGHUP, then SIGKILL after 2s if still alive); scrollback dropped; the next "New terminal" always starts a fresh process (verify the reuse path with a test: close "2", open new -> new pid, empty scrollback). UI: confirm when a foreground process runs (P2 if the daemon cannot tell). |
| W-05 | P0 | WS-08 | new `features/workspaces/NeedsInputBanner.tsx`, `ChangesView.tsx`, `features/tasks/task-events.ts` | Banner per 4.29 under the workspace header for needs-input tasks; question text from the latest needs-input event (if the payload has none, the fallback sentence); [Answer in terminal] switches to Terminal and focuses Terminal 1; [Resume] sends `agent.resumed`. |
| W-06 | P1 | WS-09 | `ChangesView.tsx` | Remove the in-header notice line; results and errors of commit/push/PR go to toasts (errors with [Show details]). Busy state stays in the button (spinner + locked width). |
| W-07 | P1 | WS-10 | `features/git/GitGraph.tsx` | Ref chips capped at 2 + "+N" chip with tooltip listing the rest; message column `min-w-0 truncate`; graph-to-message gap 12; Refresh moves onto the summary row as an icon button. |
| W-08 | P1 | WS-12, WS-21, WS-20, NAV-34 | `features/terminals/TerminalPane.tsx`, `AgentPanes.tsx`, `ShellPanes.tsx` | Pane header per 4.23: fixed 32px, 24px icon buttons, maximize/restore (`Mod+Shift+Enter`), state text + last activity, needs-input state text in signal (no bar or tint since T-0015), focused-pane outline, title button with pointer cursor and "Open workspace" tooltip. |
| W-09 | P1 | WS-13 | `packages/daemon/src/agents/agent-runner.ts`, `packages/daemon/src/agents/__tests__/agent-runner.test.ts`, `ShellPanes.tsx` | Start the agent without echoing its full launch command (run it through a short wrapper script or clear the line before exec; test that the scrollback does not contain the settings path). Label Terminal 1 "Agent" only when `task.agent` is set; otherwise "Terminal 1". |
| W-10 | P1 | WS-14 | `TerminalView.tsx`, `packages/daemon/src/terminals/terminal-service.ts` | Debounce `fit()` to 100ms on ResizeObserver; send resize only when cols/rows change; on re-attach send the current size before replaying scrollback; cap replayed scrollback to the last screen + 1000 lines. |
| W-11 | P1 | WS-18 | `lib/view-store/`, `Dashboard.tsx` | Per-workspace last tab `tabByTask: Record<string, WorkspaceTab>`; open rules per 5.4 (running/needs-input -> Terminal; new workspace -> Terminal; else last tab, default Terminal). |
| W-12 | P1 | WS-19 | `AgentPanes.tsx`, `lib/panes.ts`, `lib/view-store/` | Header 44: title + count, Segmented layout 1 / 2 / 4 / Auto (persisted), "Add a pane" Combobox (search by id/title). Last pane spans the remaining columns so no hole. |
| W-13 | P1 | WS-29 (hint part) | `ShellPanes.tsx` | Remove the "Terminal 1 runs the agent..." line; New terminal moves into the tab row's right side as an icon+label button with tooltip "New terminal  Ctrl+Shift+`. Terminal 1 runs the agent." |
| W-14 | P1 | WS-17 | `TaskDetail.tsx`, `features/tasks/FanOutForm.tsx` | Agent action: "Start agent" when none runs, hidden while running/needs-input, "Restart agent" after failed/ended. Fan-out moves to the "..." menu as "Run more tries..." (dialog with count + checkbox) and is hidden for running tasks. |
| W-15 | P2 | WS-30 | `TerminalPane.tsx`, `TerminalView.tsx`, `styles.css` | Visible xterm scrollbar on hover; "Jump to latest" pill when scrolled up. |
| W-16 | P2 | WS-30 (find, links) | `TerminalView.tsx`, `package.json` | ASK OWNER FIRST: add `@xterm/addon-search` (Mod+F find bar 28px top-right: input, count, prev/next, case, regex) and `@xterm/addon-web-links` (underline on hover, open in new tab). |
| W-17 | P2 | WS-31 | — | Dropped for now: a CJK mono fallback needs another font package; system fallback stays. |

### PR 4 — Sidebar, table, board, details

| Id | Pri | Fixes | Files | Change |
|---|---|---|---|---|
| L-01 | P0 | NAV-03, NAV-06, NAV-07, NAV-08, RA-06, WS-25 | `features/tasks/TaskTable.tsx`, `styles.css` | Table per 4.25: fixed 40px rows, Id column 72, title truncates with relation chips inline, container-query column sets (>=1000 / 760-999 / 560-759 / card list < 560), Age removed (tooltip on Last activity), Changes/PR hidden when empty, nowrap times, sticky header, right-edge fade. Drop `min-w-[52rem]`. |
| L-02 | P0 | NAV-05 | `TaskTable.tsx`, `TaskBoard.tsx`, `lib/tasks.ts` (`sortTasks`), `lib/view-store/` (`sort`) | Stable default sort (state group order, then id desc); sortable header buttons with `aria-sort` + arrow; freeze row order while the pointer is over the table or for 2s after keyboard navigation (`useFrozenOrder` hook). |
| L-03 | P0 | NAV-04, RA-05 | `features/tasks/StateFilter.tsx`, `Dashboard.tsx` | Filter per 4.30: measured chip row with "+N" overflow menu at main >= 900; "State" menu button below 900; needs-you states first; counts follow search. |
| L-04 | P1 | RA-26, RA-28, RA-23 (table part) | `TaskTable.tsx` | Whole-row click target (stretched button), row hover/selected/selection-active styles, roving tabindex on rows, Enter opens workspace, `i` details, Shift+F10 menu. |
| L-05 | P1 | NAV-21 | `TaskBoard.tsx`, `Dashboard.tsx` | Board per 4.26: full-height columns with own scroll, "Show finished" toggle, filter drives columns, needs-you left border, edge fades, single-column mode < 768. |
| L-06 | P1 | NAV-09, NAV-11, NAV-14 | `features/tasks/TaskDetail.tsx`, `TaskEditForm.tsx`, `CompareTries.tsx`, `FanOutForm.tsx` | Details per 4.27: 40px header, action row, banners, collapsible remembered sections in the new order, Notes section with empty state, edit mode replaces title/notes with focus in Title and sticky Save/Cancel footer, new copy for ports/tries/keep. |
| L-07 | P1 | NAV-12, WS-32 | `features/tasks/Timeline.tsx`, `lib/tasks.ts`, `features/tasks/task-events.ts`, all `formatAge` callers | One `formatAge(date, now, 'short' \| 'long')` per 5.7 with exact-time tooltip; Activity uses relative times, groups consecutive identical events ("×4"), actor "You"/"Agent"/"Daemon". |
| L-08 | P1 | NAV-13 (details menu) | `TaskDetail.tsx` | "..." menu: Save as template, Run more tries..., separator, Cancel task, Delete task (both danger, confirm). Anchored under the button. |
| L-09 | P1 | NAV-15, WS-24, RA-30 | `Dashboard.tsx`, `WorkspaceList.tsx`, `TaskTable.tsx`, `components/ui/SearchField.tsx` | SearchField with clear button; Esc clears then blurs; filter-miss empty states with exact copy from 4.19 ("No tasks match “zzzz”" + Clear filter; "No matches in natamux (8 hidden)"); state counts follow the search. |
| L-10 | P1 | NAV-17, RA-23 | `WorkspaceList.tsx`, `WorkspaceRow.tsx`, new `hooks/useRovingFocus.ts` | Tree is one tab stop; keys per 4.9 (arrows, Home/End, Left/Right groups, Enter, F2, Shift+F10, Delete, type-ahead). Row "..." button gets `tabIndex={-1}`. |
| L-11 | P1 | NAV-23, NAV-27 (anatomy) | `WorkspaceRow.tsx` | Row anatomy per 4.9: age on line 1 swapping with "..." on hover/focus; slug gets full line 2; rename field replaces only the title line (24px), select-all in both entry paths, focus returns to the row; finished rows use `--muted` color, no opacity. |
| L-12 | P1 | NAV-24 | `features/app/NeedsYouAnnouncer.tsx`, `features/app/Dashboard.tsx` | Needs you per 4.12: no sidebar section since T-0022; the tree's attention cards and the title bar pill show who needs the user. |
| L-13 | P1 | WS-23 | `Dashboard.tsx`, `features/workspaces/NoWorkspace.tsx` | Enter / double-click / palette open a workspace-less task in the No-workspace main view (EmptyState with [Create workspace] + branch Combobox + [Start agent]); after "Create workspace" in details, open the new workspace on Terminal (same as the dialog path). |
| L-14 | P1 | NAV-31 | `Dashboard.tsx` (view header), `AgentPanes.tsx` | View titles 15/600 + count badge; view header 44 per 4.29. |
| L-15 | P2 | NAV-25, NAV-26 | `WorkspaceList.tsx`, `lib/workspace-groups.ts` | Pinned header count; repo prefix on pinned rows; collapsed group shows a state dot when it hides the current or a needs-you workspace. |
| L-16 | P2 | NAV-27 (handle) | `ui/ResizeHandle.tsx` | Double-click and Enter reset to default; Home/End = min/max; Shift+arrow 64px; `aria-valuetext`; drag below 180 collapses the sidebar. |
| L-17 | P2 | — | `WorkspaceRow.tsx`, `lib/view-store/` | Unseen marker: a dot when the task changed state since it was last opened (`lastSeen` map); title stays 400 weight. |

### PR 5 — Keyboard, palettes, deep links, dialogs, polish

| Id | Pri | Fixes | Files | Change |
|---|---|---|---|---|
| K-01 | P1 | principle 3, RA-23 | new `lib/commands/`, `Dashboard.tsx` (replace the keydown `switch`), `TerminalView.tsx` | Command registry per 4.17 and keymap per 5.1, with `when` contexts (list focused, workspace open, review state). One global dispatcher; xterm `attachCustomKeyEventHandler` lets through only Mod chords on macOS, and F1/F6/Ctrl+Shift chords on Windows. |
| K-02 | P1 | principle 1 and 3 | new `features/palette/CommandPalette.tsx`, `TitleBar.tsx` | Mod+K / F1 palette and Mod+J jump palette per 4.17 (frozen order, groups, `>`/`#` prefixes, Alt+1..9, Shift+Enter to Agents, create fallback rows, fuzzy highlight). Title bar command center and needs-you pill open them. |
| K-03 | P1 | NAV-19 | new `features/app/ShortcutSheet.tsx` | `?` sheet per 4.18, generated from `lib/commands/`. |
| K-04 | P1 | WS-22 | new `lib/route.ts`, `lib/view-store/`, `main.tsx`, `packages/daemon/src/http/server.ts` (SPA fallback) | Routes per 5.5 with history API; store <-> URL sync; back/forward; daemon serves `index.html` for unknown GET paths that accept HTML. |
| K-05 | P1 | NAV-18 | `features/projects/IssueImport.tsx` | Error state per 4.19 (danger icon, friendly sentence "GitHub CLI is not signed in. Run `gh auth login` in a terminal, then try again.", [Retry], "Show details" with the raw text); button label "Import" disabled with reason until something is picked, then "Import 3 issues". |
| K-06 | P1 | NAV-28, WS-28 | new `ui/Combobox.tsx`, `features/workspaces/NewWorkspaceDialog.tsx`, `TaskDetail.tsx` | Branch picker Combobox: groups "Recent" (default, labelled "(default)", then current + last used; the picker starts on the default branch), "Branches", "Task branches" (natamux/* collapsed by default), "Remote branches" (`origin/<name>` with no local branch of that name, also never fetched; collapsed; the native menu shows "Loading remote branches…" while origin is asked; T-0188); type to filter. Start task button `aria-disabled` with reason "Enter a title". Dialog "Start a task", two `<fieldset>` groups, each named by a `sectionTitle` heading: "Context" (Title, Labels (the label picker of Add task), Context from when the project offers more than one source, Notes 6 rows for "My notes" or Reference for any other source, Attachments; "An agent skill" in Context from when the agents have a skill, with a Skill field before Reference: a button "Pick a skill" (then the skill name) that opens the SkillPicker; Start reasons "Pick a skill" and "Pick an agent to run the skill") under a 12 muted line that says what the agent reads for the picked source; then "Workspace and agent" (Project, Branch from, Agent, Task flow: Full flow by default or One agent, which needs an agent). Title gets focus; Mod+Enter. |
| K-07 | P2 | NAV-29 (part) | `features/projects/RepoPanel.tsx` | Folder field with validation message; in the desktop app a **Browse…** button opens the native folder dialog (`window.natamux.pickFolder`); dialog fixes come from F-05. Project remove is in the sidebar group menu (`DELETE /repos/:id`); rename and Projects panel actions come later. |
| K-08 | P2 | NAV-33 | `features/app/SignIn.tsx` | Show/hide token toggle (`Eye`/`EyeOff` icon button), helper "It is `NATAMUX_TOKEN` of the daemon. Without it, the daemon makes one and prints it when it starts.", busy state on Connect, inline error with `aria-describedby`. No logo work (no brand asset yet). |
| K-09 | P2 | RA-29, NAV-32 | `index.html`, `public/favicon.svg` (new), `TerminalView.tsx`, `Dashboard.tsx` | Favicon (simple SVG, theme-safe); skeletons on first load (table, sidebar); guard xterm dispose before `open` finished (`dimensions` error); close WebSocket only after it opened (no "closed before established" warning). |
| K-10 | P2 | WS-29 | — | Dropped for now: split direction for new terminals waits for real pane splitting (drag-to-edge) in a later feature. |

### Audit coverage

- All P0: NAV-01 (F-05), NAV-02 (S-01), NAV-03 (L-01), NAV-04 (L-03), NAV-05 (L-02), NAV-06 (L-01), WS-01 (F-03), WS-02 (W-01), WS-03 (F-10, W-02), WS-04 (W-02), WS-05 (W-03), WS-06 (W-04), WS-07 (S-01, W-03), WS-08 (W-05), RA-01 (S-01), RA-02 (S-02), RA-03 (S-03).
- All P1: NAV-07..08 (L-01), NAV-09 (L-06), NAV-10 (F-07), NAV-11 (L-06), NAV-12 (L-07), NAV-13 (F-11, L-08), NAV-14 (L-06), NAV-15 (L-09), NAV-16 (S-06), NAV-17 (L-10), NAV-18 (K-05), NAV-19 (S-05, K-03, F-08), NAV-20 (F-12), NAV-21 (L-05), NAV-22 (F-06, F-10), NAV-23 (L-11), NAV-24 (L-12); WS-09 (W-06), WS-10 (W-07), WS-11 (F-04), WS-12 (W-08), WS-13 (W-09), WS-14 (W-10), WS-15 (W-02), WS-16 (S-02), WS-17 (W-14), WS-18 (W-11), WS-19 (W-12), WS-20 (W-08), WS-21 (W-08), WS-22 (K-04), WS-23 (L-13), WS-24 (L-09), WS-25 (L-01, W-02), WS-26 (F-06), WS-27 (W-03, F-08), WS-28 (K-06); RA-04 (S-05), RA-05 (L-03), RA-06 (L-01), RA-07 (W-03), RA-09 (S-07), RA-10/11/12 (F-01), RA-13 (F-07), RA-15 (F-01), RA-18 (S-09, partial), RA-21 (F-07), RA-23 (S-08, L-04, L-10), RA-24 (F-06), RA-25 (F-05), RA-30 (L-09).
- P2 included: NAV-25/26 (L-15), NAV-27 (L-11, L-16), NAV-29 (F-05, K-07 part), NAV-30 (F-01), NAV-31 (L-14), NAV-32 (K-09), NAV-33 (K-08), NAV-34 (W-08), WS-30 (W-15, W-16), WS-32 (L-07), WS-33/35 (F-15), WS-34 (S-05), RA-08 (S-10), RA-14 (F-01), RA-16 (F-01), RA-17 (F-03, F-04), RA-19/20/22 (F-02), RA-26/28 (L-04), RA-27 (F-14), RA-29 (F-13, K-09), RA-31 (W-13), RA-32 (F-08), RA-33 (K-08).
- Dropped or partial, with reason:
  - RA-18 (P1) partial: body stays 13px by default (density matches VS Code and keeps 2-line rows on a 900px screen); a Large UI size (14px) is one click away in the account menu.
  - WS-31 (P2) dropped: needs a CJK mono font package.
  - WS-29 (P2) split-direction part dropped until pane splitting exists; the hint part is done (W-13).
  - NAV-29 (P2) repo rename, and remove in the Repos panel, wait for a rename endpoint. Remove is in the sidebar group menu.
  - NAV-33 (P2) logo part dropped: no brand asset yet.
  - W-16 (terminal find and links) waits for the owner's OK on two packages.

### Done checks for every PR
- Light and dark screenshots at 1440, 1280, 1024, 768 and 390 with `playwright-cli` (All tasks, workspace Terminal, Changes, Agents, a dialog, the palette).
- Keyboard-only pass: reach and use every control touched by the PR; Tab order and focus return as in 5.2.
- Contrast check of any new color pair with `tools/contrast.py`.
- `pnpm` typecheck, lint and tests run in Codespaces or CI only (not on the local machine).
