# Alcyo user guide

**English** · [中文](guide.zh.md) · [Back to the README](../README.md)

- [Install](#install)
- [First start](#first-start)
- [What you can do](#what-you-can-do)
- [Circle, then say it](#circle-then-say-it)
- [Crop, inbox and mark](#crop-inbox-and-mark)
- [Import a document](#import-a-document)
- [Export](#export)
- [Let others watch](#let-others-watch)
- [Online meetings and recordings](#online-meetings-and-recordings)
- [Languages](#languages)
- [Shortcuts](#shortcuts)
- [Not in this app yet](#not-in-this-app-yet)

## Install

Download the package for your system from [Releases](https://github.com/HsiangNianian/alcyo/releases/latest): `…-macos.dmg` (or `.zip`), `…-linux.tar.gz` or `…-windows.zip`. Packages are built for macOS (Apple Silicon and Intel), Linux x64 and Windows x64. The iPad app (iPadOS 17 or later) is being tested in TestFlight. Speech is recognised on the iPad itself; the board model runs on an iPad with 8 GB of memory, when iPadOS leaves it enough, and other iPads use a remote model you set up.

- **macOS:** open the `.dmg` and drag Alcyo to Applications. It is signed and notarized, so it opens like any other app. Each package also comes as a `.zip` holding the same app.
- **Linux:** unpack the archive and run `./install.sh`. It installs into `~/.local` and needs no root. Run it with `--uninstall` to remove it. Your data is kept. Later versions can be installed from the app, as below.
- **Windows:** unpack the archive and run `bin\alcyo.exe`. There is no installer, and it does not update itself yet.

An installed Linux copy checks for a new version shortly after it starts. When one is out, **Update to** *version* appears. Click it to download and install in the background. A meeting in progress carries on. Then click **Restart to update**. The new version runs after the restart.

You can also run `alcyo --update` in a terminal. Restart Alcyo afterwards to use the new version.

The macOS and Windows apps don't update themselves. Download new versions from Releases.

## First start

Speech models are not in the package. On first launch you tick the languages your meetings use, and their **voice packs** download together in the background:

| Voice pack | For | Size |
|---|---|---|
| 中文 | Chinese, with SenseVoice, which also hears Cantonese and English mixed into Chinese | about 240 MB |
| Live captions | Chinese words appearing as people speak (comes with 中文) | about 167 MB |
| English | English, more accurately, with Parakeet | about 663 MB |
| 日本語 | Japanese, with ReazonSpeech | about 160 MB |
| Tell speakers apart | Naming new voices A, B, C (CAM++ and Nemotron) | about 132 MB |

On a Mac or an iPad, Apple's own recognizer works without any of them and listens until they arrive. Packs can be added or deleted any time in **Settings › Speech**. Every package carries the 334 MB model behind meeting search.

Settings then opens on **Board model**: download a model that runs on this computer, or set up a remote one (see [models and privacy](models-and-privacy.md)). The voice packs keep downloading meanwhile.

Click **Start listening** (or press `Space`), or type a line in the transcript's input and press Enter.

## What you can do

| During the discussion | After the discussion |
|---|---|
| **Talk and draw**: flows, topics, nested items, questions, formulas and notes share one board. | **Summarize**: collect conclusions, decisions and to-dos into a summary you can edit, tick off and copy. |
| **Circle and refer**: circle things, then say or type "connect these two" or "star this", and the model knows what you mean. On a computer, the bar over a circle also makes one topic or a typed change, shown first; on the iPad, tap a button on the card or type a line instead of speaking. | **Replay and fork**: watch the board grow, seek, change speed, or start a new board from any recorded moment. |
| **Correct the board**: select something to strike, circle, underline, star or highlight it, change its words or remove it. Undo and redo cover all of it. | **Trace who said what**: hover a speaker to see their part of the board; jump from an item to the line behind it. |
| **Tell speakers apart** by voice and give them real names; the same voice keeps its name. | **Find a meeting** again in the sidebar, or search all of them, and carry on where it stopped. |

**Who is in the meeting.** A new meeting (`Ctrl+N`) first asks who is in it. Every saved person you tick is kept with the meeting, however many, to say who is who. Voices are told apart for up to 8 people: under **Exactly**, those ticked and **Others, not saved** together count up to 8, and the dialog shows the number the meeting will keep.

Light mode uses whiteboard markers; when the system is dark, the board becomes a chalkboard.

When a long board is shown whole and too small to read, or you have moved the view away, the board offers **↓ Back to latest**: tap it to bring what was last written up to a readable size, on the desktop and the iPad alike. It moves only when tapped; nothing zooms in by itself.

## Circle, then say it

### On a computer

The transcript's input is not the bar's **Type what to change…** (below): a line typed there, like one said, is a line of the meeting and takes the circle with it. Two titles apart, made one topic, keep the board's order, whichever was circled first, and the new topic takes the place of the first of them. A diagram's boxes stay in their diagram, and a page's block or a clip cannot go under a topic: the bar says why. One box of a diagram, or one piece of writing in it, can still be renamed.

Click **Circle** in the tool bar under the board, then drag around things on the board. Draw as many loops as you like; everything with its middle inside a loop is taken in, up to eight. The next line, spoken or typed, carries those targets to the model, and the circles go away. `Esc` or the same button cancels. Circles never become part of the board or its exports.

To change it directly instead, without speaking or without a model: once something is circled, a small bar shows above the tool bar with **One topic** (**Rename** when only one thing is circled) and **Type what to change…**. Loops add up, so a second loop brings in another title elsewhere on the board.

- **One topic**: give the name, check the outline and click **Make**. Or type `one topic “Safety check”` under **Type what to change…** and press Return: the same outline opens, then click **Make**. When the things circled sit under the same title, the new topic is made inside that title, holding them. With only one thing circled, the button and the confirmation both say **Rename**.
- **Rename and note**: type `rename to “Safety check”` or `note: due Friday`, click **Preview** to see what “This will:” lists, then **Apply**.

These are handled on the computer and need no model; anything else says first where it would go, and is sent only when you click **Send**. **Cancel** or `Esc` closes it with the board unchanged and the circle kept; any change made comes back with one **Undo**. While it is open, what is said in the meeting and lines typed into the transcript go to the meeting as usual: they do not take the circle away and are never mixed into the change. With more than eight circled, the earliest are let go, so the bar only says so and offers no change, rather than change just eight of them; circle eight or fewer and try again.

The iPad works differently: a circle brings up a card, its buttons and simple typed lines are done on the iPad with a preview first, and speech counts as a command only after you tap **Voice**. On the computer speech is never the circle's command: the next line goes to the board model as every line of the meeting does; to preview a change first, use the bar above.

### On the iPad

**An example.** Say you want “Buy tickets” and “Pack bags” under one title. Tap **Lasso** and draw a loop around both. The card says *2 circled*. Tap **One topic** and name it *Getting ready*. Check the outline and tap **Make**.

You can also tap **Type what to change…** and write `one topic “Getting ready”`. Tap **Preview**, and the same alert opens. Check the outline and tap **Make**.

Both ways stay on the iPad and send nothing anywhere. One **Undo** takes it back. You never need to speak, which suits a quiet office.

**Circle.** On the pen rail, tap **Lasso**. Draw a loop with Pencil around what you want to change. Anything whose middle is inside counts, however many there are. A card then shows how many are circled, with their words. To put the lasso down with nothing circled, tap an empty spot.

**Add more.** A new loop replaces what is circled. To add to it, tap **Add** first. The card steps aside with the circled items still highlighted, and the next loop joins them. **Cancel** or `Esc` brings the card back. **Add** turns off spoken commands for the circle. It does not change whether the meeting is listening. Tap **Voice** again to say one. If a command is being carried out, let it finish first. For example, circle items 1 to 3, tap **Add**, then circle 7. The card says *4 circled*.

To circle with a finger, first turn on **Draw with finger** in the pen rail's **…** menu.

**One topic uses what is circled.** The alert shows everything circled, whatever the request names. Circle five things and name two, and it still shows five.

To combine just two, close the selection with × and circle those two.

To bring together what sits under two titles, circle only the two titles. What is under them comes along.

After a merge, a meeting name made automatically from the board's first topic may change. A name you gave the meeting stays.

**Rename.** A rename changes one thing at a time. With more circled, the card says *Renaming takes one thing; circle just the one to rename.*

**Tap a button.** The card has **Highlight**, **One topic**, **Note**, **New board** and **Remove**; with only one thing circled, **One topic** becomes **Rename**. **Group** is there when a topic's title or a diagram's box is circled, as only those show a group; plain lines don't. **Remove** takes what is under a thing too, so if something under it isn't circled, nothing is removed and the card asks you to circle that too.

**Type a change.** Tap “Type what to change…” on the card and write one line, for example:

- several circled: `one topic “Getting ready”`
- one circled: `rename to “Getting ready”`
- any time: `note: due Friday`

A line that starts with `note:` is written as a note word for word, nothing changed or cut short. With several circled, a note (from the button or typed) goes under the first thing circled only, not one under each; a typed one's preview says which: *Add “…” under “…”*.

Nothing you type takes effect by itself. For a change of words, a rename or a note, tap **Preview**. The card lists the change under “This will:”. Only **Apply** makes it. For `one topic …`, **Preview** opens the alert, and only **Make** makes it.

Some requests are unclear. You may write only `do not delete these`, or circle five things and write `delete the first one`. The card then says *Write just one change to make, or use the buttons on the circle card.* Nothing is done and nothing is sent. To remove just one thing, circle only that one again.

The buttons and the kinds of line above are handled on the iPad, for any number circled. Anything else goes to the board model. The first **Preview** or Return sends nothing yet. The card first says where it will go. Only tapping **Send** sends it. Return never sends to the model and never applies a preview. If you change the words, or it fails, the card says again where it will go before anything is sent.

The card says the request stays on the device only with the built-in model. A model service set up in Settings is shown by its host, even at 127.0.0.1. Its path and key are never shown.

What is sent is the line, with the ids and words of what is circled. Nothing outside the circle is sent, and no links between things. A spoken command works the same way. This **Send** is only for the card's requests. The meeting's own lines go to the board model as always (see [models and privacy](models-and-privacy.md)).

The model takes eight things at most. With more circled, you are asked to circle fewer. Nothing is sent cut short.

**One topic** first opens a small alert. Give the name, check the outline, then tap **Make**. With one thing circled, it is a **Rename** alert, and you tap **Rename**.

**Cancel and undo.** The × at the card's corner puts the circle away and keeps the lasso in hand. Close a preview any time before you apply it. Anything applied comes back with one **Undo**: the undo button at the bottom, or a Pencil double tap set to Undo (below).

**Say it.** Only after you tap **Voice** on the card is the next sentence a command for that circle, and only that one: speech begun before the tap, even if it is heard later, stays part of the meeting, and once the command is heard **Voice** is off again (also when it fails or is not understood), so tap it again for another. You can say things like “highlight”, “group”, “one topic”, “note” or “new board”. Nothing is ever removed by voice: if the sentence asks to remove, or the model reads a removal into it, none of it is done, and the card says so: *Not removed. To remove, check what is circled, then tap “Remove”.* Check what is circled, then tap **Remove** on the card. When a command isn't understood or can't be done, tap **Type what to change…** to type it instead, or **Voice** to say it again; if the sentence was really part of the meeting, tap **Add to transcript** to put it back. That sentence goes into neither the transcript nor the summary; a command the model has to read takes eight at most here too. Without it, speech stays part of the meeting and the circle stays on its card; so does a line typed beside the transcript. A spoken command still waiting is dropped when you circle again, switch to typing or close the card.

**Pencil double tap.** In **Settings › General › Pencil & touch › Double-tap Pencil**, choose **Undo**, **Eraser**, **Show tools** or **Nothing**. A choice you made before is kept through updates. With none made, a double tap takes up the eraser, and the next puts it back. If an earlier version left it on Undo and you would rather erase, choose **Eraser** here. The pen rail's **…** menu also has **Double-tap Pencil**. The rail is on the left unless you moved it. Each tap on the item moves to the next of Undo → Eraser → Show tools → Nothing. It is the same setting as in Settings.

**Draw with finger.** The same **…** menu has **Draw with finger**. When it is on, a finger writes and circles with the lasso. When it is off, fingers pan and zoom. It is the same setting as **Only Pencil marks the board** in Settings, with the switch the other way round.

**What changes.** The card changes the **board**, not the transcript. To fix the transcript itself, press and hold the line in the transcript and choose **Edit Text**: what was heard is kept (tap **Edited** to see it), and the board that line drew is redrawn to match. With no board model set up, the text is saved and the board catches up once you choose one.

**Recording (WAV).** A meeting keeps its recording only if **Settings › Speech › Keep the sound with the meeting** was on while it ran. Once listening stops and the recording is saved, **Recording (WAV)** is offered in Export. If it was off, that row says why. A new install has the setting on. Turn it off before you start listening if you want no sound kept. Recordings already kept stay as they are, whichever way it is set.

## Formulas

Select a topic, an item or a box on the board (on the iPad, take the **Hand** on the pen rail, then tap it) and tap **Formula** in the bar that appears; on a narrow board it is on the bar's second row, with change and remove. Type the formula in the field, for example `3 \times 4 = \boxed{12}`, and press Return (on the iPad, the check) to write it under what you selected; one **Undo** takes it back. Esc, an empty field, or tapping elsewhere adds nothing. Three commands are drawn: `\times` between two numbers, `\boxed{12}` (a box round it) and `\revise{old}{new}` (the old words struck out, the new after them). To write words beside them, put the formula in `$…$`, as in `Total $\boxed{160}$ yuan`. Anything else, an unknown command included, is written exactly as typed. PNG, SVG and PDF show the formula as drawn; Markdown keeps `$…$` for numbers multiplied or boxed, and writes the rest readably, a revision with its old words struck out.

A box's first formula is written inside the box, under its name. Click its words to choose the formula alone; click the name or the box's blank to choose the box. On a computer, while the bar is open, a dashed outline shows what it acts on: **Remove** takes the formula alone, or the box with everything under it, its formula too.

## Crop, inbox and mark

**Crop.** On an imported page, click **Crop** in the same tool bar and drag a box over the part you want: a figure, a few table rows, a paragraph. It becomes a card beside the page, showing that part of the picture and carrying the text printed in it, so the model can read it and draw lines to it. Select the card to see where it was cut from, and drag it to put it anywhere on the board; it stays where you drop it, and only that card moves. Every export shows the card with its picture: SVG, PNG and PDF as it is, the GIF, video and replay page from the moment it was cut. Undo removes it; `Esc` or the same button stops cropping. The board model crops too: say "pull table 4 out" or "clip these two rows so we can compare them" and it cuts that block, or just the lines you quote, into a card.

**Inbox.** Drag a clip card to the left edge of the board and a copy goes into the inbox, a tray along that edge where each card peeks out; hold Alt as you let go to move the card instead. The inbox belongs to the app, not to a meeting: open another meeting and the cards are still there. Point at the tray to bring the cards out, then drag one onto any board; it lands where you drop it with its words, marks and drawing, and stays in the inbox for other boards. The cross on a card takes it out.

**Mark** draws by hand on an imported page or on a clip: a yellow, green or pink highlighter, or a red pen, picked from the colours above the tool bar; the eraser beside them takes away whatever hand marks it is dragged across. Marks on a clip stay on the card wherever it goes and go with it when it is deleted; marks on a page stay where you drew them. They are part of the board: undo, replay and exports include them. On a narrow board the tools show as icons, named in their tooltips.

## Import a document

Use **Import** in the sidebar, or drop a file on the board:

| Source | What you can do |
|---|---|
| **PDF / papers** | One board per page with the page underneath. Mark words, sentences and paragraphs; link regions and add notes. |
| **arXiv** | Paste a link or paper ID to download the PDF. |
| **PNG / JPEG / WebP / GIF** | Read the text in a screenshot or a photographed whiteboard with the local vision add-on. |

Added to a meeting that already has a board, a document also leaves a card on that board: its first page in small. Double-click the card, or choose **Open** on it, to go to the document's pages; the title bar then reads *meeting › Board 1 › document 2/5*, and clicking *Board 1* takes you back.

## Export

| Export | Use it for |
|---|---|
| **Markdown** | Key points, a Mermaid flow chart and the transcript. When the meeting time and the export time differ, the line under the title shows both. Markdown exported before 1.0 shows only the export time. Check it before you share it. |
| **PNG / SVG** | This board, as it looks on screen; SVG stays sharp at any size. |
| **GIF** | The whole meeting as the replay shows it, each board as it stood at each moment, without sound: quiet stretches are cut short and a long meeting is sped up to fit in a minute, for chats and documents. |
| **Video with sound (MP4)** | The whole meeting in real time with its recording: each board as it stood at each moment, as in the replay, following the meeting from board to board. H.264 and AAC, which chat apps and phones play. On iPad, Mac and Windows, when the meeting kept its audio (on Windows it needs Media Foundation, which N editions only have with the Media Feature Pack). |
| **Video with sound (WebM)** | The same video as WebM (AV1 and Opus), for browsers and web pages. On every platform, when the meeting kept its audio. |
| **Replay page** | One `.html` file for someone who missed the meeting. Nothing to install. With kept audio it carries the sound, and the board plays beside it. |
| **Whole meeting PDF** | A page per board, then the summary and transcript, with selectable text. |
| **Recording (WAV)** | The recording alone, as one WAV file (16-bit PCM, 16 kHz mono), with or without a board: its parts one after another in the order the replay plays them, pauses left out, the stretches marked as kept out of the meeting silent (an older recording may not have all of a spoken command marked: see the note below). Offered once listening has stopped and the recording is saved; when there is none it says why (usually keeping the meeting's sound was off in Settings: on a computer, **Settings › General › Keep the meeting's audio**) and how to turn it on. From the tools: `alcyo-tools export <root> <meeting.json> --kind wav <out>`. |

Exports always use marker on paper, whatever the window's theme, and follow the board's look below.

### White paper and black ink

A new install writes the board on plain white paper, everything Alcyo writes in black, and marks it with lines rather than colours: an underline where a highlight was, boxes and strikethrough as before. What you draw by hand (pen, highlighter, their colours), and pictures and pages, stay exactly as drawn. PNG, SVG, PDF, the GIF and videos, the replay page and sharing all follow it. Settings from before keep the colours.

To switch, open **Settings › General › Board** on a computer, or **Settings › General** on the iPad, just under the appearance, and choose **White paper, black ink** or **Colours**. The board changes at once. Only this setting changes: your meetings, and the colours of what you drew by hand, are kept as they are. On screen in the dark theme the board stays dark with light writing, so it doesn't glare, and black ink (a black pen included) shows light there. Exports, the replay page and sharing follow your choice: white paper and black ink, or the board in its colours.

### Handwriting

Under the board's look, in the same place, a sample in the interface's language shows the board's hand as chosen. **East Asian scripts (漢 あ 한)** chooses how Alcyo writes Chinese, Japanese and Korean, and **Letters & numbers (Aa 123)** how it writes Latin letters and digits. When the interface is in Chinese, Japanese or Korean, East Asian scripts comes first. In every other language, Letters & numbers comes first. East Asian scripts offers these hands.

- **Fonts** (built in): Zhi Mang Xing (志莽行书, a running hand), Yozai, LXGW WenKai and LXGW Marker Gothic, shown by these names outside Chinese. Each character is the font's own shape, with its weight and open spaces, and appears whole rather than stroke by stroke. Each card marks what the font has: Zhi Mang Xing 漢, Yozai and LXGW Marker Gothic 漢 あ, LXGW WenKai 漢 あ 한. Kana and Hangul are written in the chosen font where it has them.
- **Shouji** and **Standard**: pen strokes, written stroke by stroke.
- **Fonts from this device**: 李国夫手写体, 神韵英子楷书, 青叶手写体, 华阳手写体 and 云烟体 can't be given away with Alcyo. They are named under **Import a font from this device…**, which takes one in if you have it, on a computer or the iPad; only the exact original file is accepted, and only those imported are offered as hands. It stays on this device only. A copy that was changed or damaged is shown as such and can be imported again.

A new install writes in Zhi Mang Xing, and a choice made before (Standard or Shouji) is kept. Only a character the chosen hand lacks is written another way. A Chinese character the font lacks is written in Shouji's strokes, then Standard's. If neither has it, LXGW WenKai and then Yozai are tried, so a rare one such as the 𠮷 in some names can still be written. Kana the font lacks are written in the built-in kana strokes. Korean the font lacks, and all Korean with Shouji or Standard, is written in the built-in Korean strokes from Xiaolai. They cover 11,171 syllables, every one but 썏, which is written in LXGW WenKai. A character none of these has may still be left blank. Under **Letters & numbers**, Kalam and Patrick Hand change the Latin letters and digits they have. Russian and any other letters they lack keep the board's own strokes, which are also the default. Exports and sharing follow the board, and meetings are not changed. Sources and licenses are in [Fonts and credits](fonts-and-credits.md#handwriting-fonts).

If commands were spoken over a circle on the iPad in a meeting with kept audio, the export panel says so: an older recording may still contain those commands, so listen to a file with sound before you share it. The recording itself is left as it is.

On iPad an export goes to the share sheet. Chat apps don't take SVG or WebM, so an SVG reaches them as a PNG of the same board and the WebM video as the MP4, made beside it; Save to Files, AirDrop and Mail get the file in the format you chose.

## Let others watch

**Share** in the top bar lets people on the same network follow the meeting in a browser, on a phone or a laptop: the board as it grows and the transcript as it is said, with nothing to install. They scan the QR code, or open the address and type the access code. They can look back through what came before, but cannot change anything.

Sharing is off until you start it, shows only the meeting that is open, and stops when you stop it or open another one; anyone on the network with the code can watch while it is on. A computer on Wi-Fi and a wired network at once lists both; the QR code is for the one picked, Wi-Fi first, since that is where phones are. Sharing is not encrypted, so use it only on a network you trust; it answers only on your local networks (not on a VPN or a proxy's tunnel), and gives up its code after too many wrong guesses.

## Online meetings and recordings

In **Settings › Speech › Listen to**, choose where the sound comes from: the **Microphone**, the **Device sound** (what the speakers or headphones play: the other side of an online call, or a recording in a media player), or **Both**, mixed. The same choice is in the menu beside **Start listening**. Under it, pick the microphone and the output to hear, or leave each on the system's default. With both and speakers rather than headphones, the other side can be heard twice. Device sound on a Mac needs macOS 14.6 or later and asks for permission the first time. On a Mac, any package can use Apple's own recognizer instead, from the same section.

## Languages

- **Hearing:** Chinese, English and Japanese, each with its own voice pack; the Chinese pack also hears Cantonese, and English mixed in. On a Mac or an iPad, Apple's own recognizer covers the languages the device supports.
- **The pen:** boards are written in Chinese, Japanese and English, and the pen also writes Korean, Russian and the accented letters of the other European languages. Chinese, Japanese and Korean follow **East Asian scripts** ([Handwriting](#handwriting)). By default Chinese characters are in a handwriting font, each appearing whole, and kana and Korean are written stroke by stroke. Shouji and Standard write Chinese stroke by stroke too. Latin letters and digits follow **Letters & numbers**, where Kalam or Patrick Hand changes the ones they have. Russian stays in the board's own strokes.
- **The interface:** English, 简体中文, 繁體中文, 日本語, 한국어, Español, Français, Deutsch, Português, Русский and Italiano. English unless you choose another in Settings, where it can also follow the system. Board labels and summaries follow the meeting's language. Translations live in [`crates/ui/i18n`](../crates/ui/i18n), one Fluent file per language.

## Shortcuts

Shortcuts work while the board has focus and leave text fields alone. On macOS, use `Cmd` for `Ctrl`.

| Key | Action |
|---|---|
| `Space` | Start or stop listening |
| `/` | Type a line |
| `Esc` | Clear the circles or the selection, or close the page or dialog |
| `Ctrl+Z` / `Ctrl+Shift+Z` | Undo / redo |
| `Ctrl+=` / `Ctrl+-` / `Ctrl+0` | Zoom in / out / fit the board |
| `M` | Show or close the map of the board |
| `Ctrl+Shift+R` | Replay; then `Space` plays or pauses, `←` `→` step and `Esc` leaves |
| `Ctrl+N` | New meeting |
| `Ctrl+Shift+N` | New board in this meeting (also the + beside the board number, at the lower right) |
| `Ctrl+K` | Search meetings |
| `Ctrl+B` | Show or hide the sidebar |
| `Ctrl+,` | Settings |
| `Ctrl+Alt+F` | Show or close the floating window, which stays above other apps (`⌥⌘F` on macOS) |

## Not in this app yet

The desktop app is a native rewrite in Rust on [GPUI](../crates/README.md). These were in the earlier Tauri app, which is no longer released, and have not been rebuilt yet: free editing and export with Excalidraw, and a global microphone shortcut.
