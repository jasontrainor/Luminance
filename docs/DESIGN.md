# Luminance UI: layout, theme and components

A description of how Luminance looks and behaves, written so a sister app (ROMora, Resonance)
can match it. Values are exact, taken from the Slint sources in
[`desktop/crates/app/ui/`](https://github.com/jasontrainor/Luminance/tree/main/desktop/crates/app/ui)
(`theme.slint`, `components.slint`, `home.slint`, `item.slint`, `player.slint`,
`settings.slint`, `login.slint`, `osk.slint`, `main.slint`) and the phone app's
[`remote/lib/ui/theme.dart`](https://github.com/jasontrainor/Luminance/blob/main/remote/lib/ui/theme.dart).
When in doubt, read those files: they're short and commented.

## 1. What it's for, and the principles behind the look

Luminance is a "10-foot" app: a PC plugged into a TV, used from the sofa with a gamepad, a
keyboard, a mouse or the phone remote, all at once and interchangeably. Everything below follows
from that.

- **Dark, picture-led, calm.** A near-black background; the content's own artwork (backdrops,
  posters) carries the colour. Chrome is translucent white on dark, never grey boxes.
- **One accent.** Brand orange (#ff9900), with the logo's orange → yellow gradient for a few
  "brand" moments (progress bars, the Viewing tag). Accent marks state (selected ✓, section
  headings, "on" switches, playing speaker), not decoration.
- **Focus is white.** Whatever has focus (from keys, gamepad, phone or mouse hover) turns solid
  white with dark text. It's the one thing on screen that's white-filled, so it reads from across
  a room.
- **Everything scales with the window** (one factor, `s`), so proportions are the same in a
  1280-px window and on a 4K TV.
- **Plain words.** Labels say what happens ("Play from start", "Back to the menus"), hints say
  why. Middle dot ` · ` separates facts; typographic minus (−) and × in numbers.
- **Fast.** Nothing waits on decoration: lists show placeholders and fill in; pictures fade in.

## 2. Scale

`Theme.s = clamp(window_width / 1280px, 0.7, 3.0)`, updated on every resize. **Every** length is
written as `N px * Theme.s`. Design at 1280 × 720 (16:9); the window's preferred size is
1280 × 720, minimum 800 × 450. All px values in this document are at s = 1.

## 3. Colour tokens

| Token | Value | Use |
|---|---|---|
| `bg` | `#080b12` | Window background, scrims are made from it |
| `surface` | `#161a22` | Settings rows, cards' empty art, panels' inner boxes |
| `surface-hi` | `#222836` | Text fields, search box, keyboard preview |
| `text` | `#f4f5f7` | Primary text, icons |
| `text-dim` | `#aab0bc` | Secondary text (meta lines, unfocused tabs/titles) |
| `text-faint` | `#6c7383` | Hints, subtitles of cards, placeholders, footers |
| `accent` | `#ff9900` | The accent (see above) |
| `accent-deep` | `#ff5500` | Start of the brand gradient |
| `accent-2` | `#ffe000` | End of the brand gradient |
| `brand` | `linear-gradient(90deg, #ff5500 0%, #ff9900 52%, #ffe000 100%)` | Brand pills/tags |
| `progress` | `linear-gradient(90deg, #ff5500 0%, #ff9900 60%, #ffb800 100%)` | Watched progress, seek bar |
| `focus` | `#ffffff` | Focused element fill / ring |
| `good` | `#59d49b` | "Watched" ✓ badge |

Text on a focused (white) element is `#0b0d12`; secondary text on it `#333a48`–`#3a4150`.

Translucent whites used for chrome (on dark):

| Alpha white | Use |
|---|---|
| `#ffffff14` | Button resting fill, hovered list row |
| `#ffffff1a`–`#ffffff1c` | Active tab, active season, sound pill resting |
| `#ffffff24`–`#ffffff30` | Icon button hover, primary button, track of bars |
| `#ffffff2a` | Primary (first) action button resting |

Dark glass for overlays: panels `#10131bf4`, prompt cards `#10131bf0`, tooltips/value bubbles
`#0b0d12e8`, toast `#1d2333f0`, keyboard `#0d1018f4`, info panel dim `#05070cd8`, click-away
dim behind side panels `#00000060`.

## 4. Typography

System sans (Slint's default; on the target Linux box that's Noto Sans). Default 16 px.

| Token | Size | Typical weight | Use |
|---|---|---|---|
| `fs-hero` | 44 | 800 | Hero titles (item page uses 1.1×, login 1.3×) |
| `fs-title` | 26 | 700–800 | Screen titles (×1.2, 800), panel titles, row titles (×0.8, 700) |
| `fs-body` | 17 | 400 / 600 | Body, button labels (600), meta lines |
| `fs-small` | 14 | 400 / 600–700 | Card titles, section headings (700, accent), tooltips |
| `fs-tiny` | 12 | 400 / 700 | Card subtitles, hints, badges, alphabet rail |

Rules: overviews are clipped to N lines (3 on Home, 3–5 on item pages) with line height
1.4 × font size and end in "…"; single-line labels elide. Section headings are accent coloured,
small, bold; in panels they're upper-case with 1.2 px letter-spacing.

## 5. Spacing, radii, sizes

| Token | Value |
|---|---|
| `pad` (screen side margin) | 48 |
| `gap` (between cards) | 16 |
| `radius` | 10 (cards, rows, list items); panels use radius × 1.6–2 |
| Poster card art | 150 × 225 (2:3) |
| Wide card art | 290 × 163 (16:9) |
| Card text block under art | 52 (title + subtitle) |
| Pill button height | 52 (FocusButton), 44 (sound pill), 40 (tab) |
| Icon button | 52 round (46 in headers) |
| Page (‹ ›) button | 44 round |
| Side panel width | 440–460, full height, right edge |

Pills are fully rounded (`border-radius = height / 2`). Cards and rows use `radius`.

## 6. Motion

| Token | Value | Use |
|---|---|---|
| `quick` | 120 ms | Focus/hover colour changes, switch thumb, bar thickness |
| `smooth` | 220 ms | Row scrolling (ease-out), fades of rows, picture fade-in |
| — | 200 ms | Player overlay fade in/out |
| — | 300 ms | Backdrop cross-fade |
| — | 180 ms | Prompt/skip button sliding up when controls appear |

Motion is short and functional; nothing bounces. Pictures fade in from transparent when they
arrive (never pop).

## 7. Focus and input model (the most important part to copy)

- **Focus lives in the app logic, not the widgets.** Each screen has *zones* (e.g. tab bar,
  buttons, seasons, episodes, sections) and an index within the zone. Keys, gamepad, phone and
  mouse hover all move the same focus, so there is only ever one highlight. Widgets get
  `focused: bool` from the model.
- **Hover = focus.** Moving the mouse over something focuses it (same white highlight). Hover
  never scrolls anything (nothing moves under the pointer); keys/gamepad/phone focus changes
  *do* scroll the focused thing into view (`ensure-x` / `ensure-y` with a 12 px margin, or `pad`
  for horizontal strips).
- **D-pad**: Up/Down move between zones (skipping empty ones), Left/Right within a zone.
  Select activates. Back goes up a level: a side panel closes first, then focus returns to the
  top zone, then the previous screen. Play/Pause key plays the focused item directly.
- **Focused looks:** buttons/tabs/list rows → white fill, dark text, buttons also get a soft
  white glow (`drop-shadow 24px #ffffff40`). Cards → a 3 px white ring drawn 4 px outside the art
  (radius + 4), title goes from `text-dim`/400 to `text`/600. Round person photos → 4 px white
  border.
- **Mouse extras** that keys don't need: ‹ › page buttons at the ends of the focused row, a
  round ▶ in the middle of playable cards on hover, an alphabet rail on library grids, tooltips
  on icon buttons, the wheel moves rows (one notch ≈ one row; touchpad deltas are accumulated to
  ±50 px first). The pointer hides with the player controls.
- **Text entry**: an on-screen keyboard for gamepad/remote; the phone's own keyboard opens
  automatically when a text field is active on the TV.

## 8. Components

### Tab bar (top of Home, libraries, Search, Settings)
Height 64, at y = 12. Left: the app mark (34 × 34) at x = pad − 8, then a 10 px gap, then
the tabs: pills 40 high, label + 28 px padding, 6 px apart. Resting: transparent, `text-dim`,
400. Active: `#ffffff1c` fill, `text`, 600. Focused: white fill, `#0b0d12`, 600. Tabs: Home, one
per library, Favourites, Playlists, (Live TV), Search, Settings.

### Card
Art (poster or wide) with radius 10 and `surface` behind it; if there's no picture, the title is
centred in `text-faint`. Below the art (+8 px): title (`fs-small`) and subtitle (`fs-tiny`,
`text-faint`), both one line, elided. Overlays on the art:
- watched progress: a 5 px bar along the bottom, `#00000080` track, `progress` gradient fill;
- watched ✓: 26 px `good` circle, dark ✓, top-right 8 px in;
- count badge (unwatched episodes): accent pill 26 high, dark bold `fs-tiny`, top-right;
- play button (mouse hover, playable only): 58 (poster) / 64 (wide) circle, centred,
  `#0b0d12c0` with a 2 px `#ffffffb0` ring and white ▶; under the pointer it turns `accent`
  with a dark ▶. Clicking it plays; clicking elsewhere on the card opens the item.

### Pill button (`FocusButton`)
52 high, fully round, padding 20 left/right, 10 between an optional leading glyph and the label
(`fs-body`, 600). Resting `#ffffff14`; *primary* (the first, main action) `#ffffff2a`; focused
white + glow. Used for item actions (Play, Mark watched, Favourite, Playlist, Play on…, Info),
library tools (Sort, Filter), prompt buttons, Skip intro.

### Icon button
Round, 52 (46 in page headers); resting transparent, hover `#ffffff24`, focused white with a
dark icon. Icon is 56 % of the button. Tooltip on hover: `#0b0d12e8` bubble, radius 8, 32 high,
`fs-small`, 10 px above (or below for top-of-screen buttons). Optional tiny bold number inside
(the 10/30 on seek buttons).

### Icons
Material Icons paths (24-unit viewbox) drawn as vectors, filled `text` (dark when focused). A
few UI glyphs are plain text characters: ▶ ↺ ✓ ○ ♡ ♥ + ⇥ ⓘ ⌕ ⏭ › ‹.

### Side panel (`ChoicePanel`)
Right edge, full height, 440–460 wide, `#10131bf4`. Title at (32, 28) in `fs-title`/700, optional
hint below in `fs-tiny` `text-faint`. List rows 48 high (62 with a detail line), radius 10,
4 px apart, 20 px side padding: a 22 px column with an accent ✓ for the selected option, label
(`fs-body`, 600 if selected), optional detail line (`fs-tiny`, faint), optional value on the
right (`fs-small`, dim, ≤ 170 wide), optional › for rows that open another list. Hover
`#ffffff14`, focus white. A click beside the panel (on a `#00000060` dim) closes it. Used for
sound presets, audio/subtitle tracks, library sort/filter, settings pickers, Play on…, Add to
playlist.

### Settings row
Full-width boxes (max 900 wide) in `surface`, radius 10, 56 high (72 with a hint), 6 px apart,
padding 20. Label `fs-body`/600, hint `fs-tiny` faint; value right-aligned `fs-body` dim
(≤ 360), or a switch, or ›. Section headings above groups: `fs-small`, 700, accent, 40 high,
bottom-aligned. Switch: 46 × 26 pill, off `#ffffff26` with a light thumb, on `accent` with a
dark thumb, thumb slides in 120 ms.

### Page buttons ‹ ›
44 round, `#0b0d12c0`, 1 px `#ffffff30` border, white chevron; hover turns white with a dark
chevron. Centred vertically on the art, at the row's left/right margins; only on the focused
row and only when it can scroll that way.

### Notice (toast)
Bottom-right, 32 px in from the edges, 52 high pill, `#1d2333f0`, soft shadow
(20 px, `#00000080`), `fs-body`, at most 60 % of the width. Gone after a few seconds.

### On-screen keyboard
A floating card `#0d1018f4`, radius 20, big shadow (40 px `#000000c0`), 20 px padding. Header:
the field's name in accent `fs-small`/700 and a preview box (`surface-hi`, radius 10) with the
text and a caret. Keys 62 high with 8 px gaps; focused key white.

### Spinner / buffering
A 40 px ring (`#ffffff20`, 4 px) with a rotating accent "◜" (buffering in the player: 64 px dark
circle with a white one).

## 9. Backdrops and scrims

Every big screen sits on the focused item's backdrop, cover-fitted, fading in over 300 ms, with
three scrims made from `bg` so text always reads:
1. left → right: `bg` at 95 % → 55 % at 45 % width → 0 at 75 %;
2. bottom → top: `bg` 100 % → 85 % at 35 % height → 0 at 70 %;
3. top fade, 150 high: 88 % → 60 % → 0, so the tab bar stays readable over bright pictures.

The login screen instead uses a radial gradient `#1b2235` → `bg` (70 %).

## 10. Screens

### Home
- Backdrop of the focused card, tab bar on top.
- **Hero** at x = pad, y = 96, 60 % wide, down to just above the rows: the item's logo image
  (≤ 420 × 110, left-aligned, contain) or its title (`fs-hero`, 800, ≤ 760 wide); a meta line
  (`fs-body`, dim: "1997 · TV-Y7 · 22 min · ★ 7.4"); the overview, 3 lines max (≤ 720 wide).
- **Rows** start at 46 % of the height. Each row: title (40 high, `fs-title` × 0.8, 700; dim
  unless focused), then a horizontal strip of cards starting at x = pad with `gap` between.
  Row pitch = 40 + art height + 52 + 28 gap. Posters for libraries, wide thumbs for Continue
  Watching / Next Up.
- The **focused row is always the top row** of the rows area: moving down slides the rows up
  (220 ms ease-out) and rows above fade out. The strip scrolls sideways to keep the focused card
  in view, each row remembering its column.
- Rows: Continue Watching, Next Up, suggestion and mood rows, Latest in each library, etc.

### Library grid (a library tab)
- Tab bar; header at y = 84, 60 high: library title (`fs-title` × 1.2, 800), item count
  (`fs-body`, faint), then right-aligned pill tools (Sort, Filter, …).
- Grid of cards from y = 156, `pad` margins, `gap` between, row pitch = art + 52 + 1.5 × gap.
  Columns fill the width.
- **Alphabet rail** on the right edge (#, A–Z), 10 px in, letters `fs-tiny` bold dim; the
  hovered letter gets an accent pill with a dark letter. Clicking jumps to that letter.
- Sort/filter open in the side panel. Pictures load only for cards on or near the screen.
- **Search** is the same screen: the header becomes a 56-high round search box (`surface-hi`,
  2 px white border when focused, ⌕ glyph, placeholder in faint), with result-kind pills (All,
  Films, Shows, Episodes, People) below.

### Item page (film, show, episode)
- Backdrop; round back button top-left (46, at pad − 12, 12).
- The whole page scrolls vertically; keys move focus and the page follows.
- **Details block** at x = pad, y = 70, up to 62 % wide (≤ 900): logo (≤ 460 × 130) or title
  (`fs-hero` × 1.1, 800); meta line; tagline (italic); overview (3 lines for shows, 5 for films);
  genres and "Directed by … Starring …" in `fs-small` faint; then a row of pill buttons 12 px
  apart: Play / Resume from 12:34 + From start, Trailer, Mark watched, Favourite, Playlist,
  Play on…, Info. The block fills 56 % of the screen height (62 % without episodes).
- **Seasons** (shows and episodes): pill tabs like the top tab bar (48 high).
- **Episodes**: a strip of wide cards ("E4 · Title", runtime). On an episode's own page the strip
  shows its season with that episode marked by a brand-gradient "Viewing" pill. Focusing an
  episode swaps the details block text to that episode.
- **Sections** below: Cast & crew (round 150 px photos, name, role), Extras, More like this —
  each a titled strip of cards.
- **Info** opens a centred panel (≤ 1000 wide, full height minus pad, `surface`, radius 16) over a
  `#05070cd8` dim: a title, a close button, and label/value rows (label column 230 wide, dim;
  values white, wrapping) in groups headed in accent caps (EPISODE, FILE, VIDEO, AUDIO ·
  2 TRACKS, SUBTITLES …). Arrow keys or the wheel scroll it; Back closes it.

### Player
Video full-screen; an overlay that fades in on any input and hides after 4 s of none (not while
paused or a panel is open), with the pointer.
- **Top band** (160 high, black 69 % → 0 gradient): back button, title (`fs-title`/700) and
  subtitle (dim) at x = pad + 58, "Ends at 21:40" right-aligned (`fs-small`, dim).
- **Bottom band** (200 high, black 85 % → 0): the **seek bar** at pad margins (4 px track
  `#ffffff30`, `progress` gradient fill; grows to 7 px with a 16 px white knob when focused or
  hovered; hover shows a time bubble and a thumbnail frame above). Below it the **controls row**
  (52 high): play/pause, back 10, forward 30, next, volume icon + a 96-wide volume bar, then
  "12:34 / 45:00" dim, a spacer, and on the right the **sound pill** (the app's own feature,
  labelled with the current preset, 44 high), audio track, subtitles, more (tune icon), full
  screen.
- Big round ▶ (104, `#0b0d12a0`) centred while paused.
- **Skip intro / Skip credits** pill (210 wide, primary, ⏭) bottom-right, visible even with the
  overlay hidden; it slides up above the controls when they show.
- **Up next / Still watching** card bottom-right (420 wide, `#10131bf0`, radius 16, shadow):
  accent heading, bold title, dim detail, a countdown bar, two pill buttons.
- Panels (sound presets, tracks, more, custom compressor) are side panels; the sound panel has a
  150-high loudness meter footer (two bars: original grey `#8a93a6`, "You hear" accent).
- OSD messages ("Volume 80%", "Speed 1.25×"): centred pill near the top, `#000000b0`.

### Settings
Tab bar; title at y = 84 (`fs-title` × 1.2, 800) with a back button on sub-pages; a list of
settings rows (see components) from y = 150, max 900 wide, with section headings. Pages: top
list of links → Display, Video, Audio (+ Speaker test), Languages & subtitles, Playback, Home
screen, Phone remote, Account, About. Choices with more than three options open the side
panel; up to three, Select cycles them. Some pages show a live preview on the right 45 %
(subtitle look preview, speaker diagram).

### Login
Radial background; left: the mark (72) and "Luminance" (`fs-hero` × 1.3, 800) with a tagline;
a Quick Connect card (`surface`, radius 15) with the big code; right (520 wide): servers found
on the network, then fields (label `fs-small` dim, 54-high `surface-hi` box radius 10, 2 px white
border when focused) and pill buttons.

### Overlays shared by all screens
Toast (bottom-right), pairing card (a PIN for the phone), on-screen keyboard (bottom-centre),
shared side-panel picker (Play on…, Add to playlist, SyncPlay).

## 11. Brand

- Name in the UI: "Luminance"; the mark is an orange/yellow logo
  ([`docs/branding/`](https://github.com/jasontrainor/Luminance/tree/main/docs/branding),
  `ui/images/luminance-mark.svg`), used in the tab bar and on the login screen. The suite shares
  the colour system; each app keeps its own name and mark.
- No other colours compete with the accent: errors are rare and use plain words.

## 12. The phone remote (Flutter, Material 3, dark)

`Palette`: bg `#080B12`, surface `#12151D`, surfaceHigh `#1A1E29`, surfaceHighest `#232838`,
outline `#2C3244`, accent `#FF9900`, accentDeep `#FF5500`, accent2 `#FFE000`, textDim
`#9AA2B8`, good `#5BD69A`, warn `#FFC266`, bad `#FF7A85`; accent gradient top-left →
bottom-right deep → accent → accent2. Theme: `ColorScheme.fromSeed(accent, dark)` with primary
= accent and surfaces from the palette; transparent app bars; navigation bar on `surface` with
an accent-tinted (18 %) indicator, accent selected icons, labels always shown, 68 high.
Section labels: `labelMedium`, upper-case, `textDim`, 1.4 letter-spacing. Large rounded cards
(radius 20–22), blurred dimmed backdrop behind Now Playing, a segmented sound-preset picker
with the brand gradient on the selected one.

## 13. Adapting this to ROMora

What should carry over unchanged: the tokens (colours, type scale, spacing, radii, motion), the
scale factor, the focus model (one white highlight driven by app state; hover = focus; keys
scroll, hover doesn't), the tab bar, pill buttons, icon buttons, side panels, settings rows,
toast, on-screen keyboard, backdrops with the three scrims, and Home's "focused row on top"
rows with a hero above.

What to map:
- **Posters → box art.** Keep 150 wide; let the height follow the platform's box ratio (or use
  the 2:3 poster size with `contain` on a `surface` background). Wide cards (290 × 163) suit
  screenshots / "Continue playing".
- **Libraries → systems.** One tab per system (NES, SNES, …) like Luminance's one tab per
  library; Favourites, Recently played, Search, Settings as in Luminance.
- **Item page → game page.** Title or logo, meta line ("1991 · SNES · 1–2 players · Platformer"),
  overview, then pill buttons (Play, Resume from save, Favourite, Info…), then sections (Save
  states as wide cards, Screenshots, More from this series).
- **Player → in-game overlay.** Same top band (back, title, play time) and bottom band with the
  same controls style; ROMora's own feature gets the labelled pill that the sound preset has in
  Luminance (e.g. the shader/filter or save-state pill). Side panels for options.
- **Accent stays orange** for the suite unless ROMora's brand calls for its own accent: if so,
  swap `accent`, `accent-deep`, `accent-2`, `brand` and `progress` only — everything else stays.
