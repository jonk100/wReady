# Writty

A personal creative workbench built with Astro 6. Writty is a single-user tool for storing, writing, and managing creative work across a range of formats — screenplays, songs, poems, short stories, blog posts, and more.

It is not a CMS. It is not a public-facing blog. It is a structured writing environment where all content lives as MDX files in version-controlled content collections, with a web interface for reading, browsing, and (selectively) creating.

---

## Stack

- **Astro 6** — static-first framework with server endpoints for form APIs
- **MDX + Content Collections** — all creative content stored as structured MDX with Zod-validated frontmatter
- **Alpine.js** — lightweight interactivity (filters, toggles, visualizations)
- **Vanilla CSS** — no utility framework; dark, editorial aesthetic
- **Vanilla TypeScript** — utilities, plugins, and scripts
- **Netlify** — deployment adapter, used only when building the site (not by `pnpm dev`)
- **pnpm** — package manager

---

## Writing a Script

Each script has one folder with everything that belongs to it: `src/content/scripts/<script>/`. There are *Her Majesty's Displeasure* and *Roofdust*. There are two editors for the same scene files, and wReady Script is also an Android app. Use any of them: they notice each other's changes.

### wReady Script, the desktop app

Open **wReady Script** from the app menu. It opens where you left off, as one continuous screenplay, with a button for each episode and **All** for the whole series.

- Click the script's title at the top left for the list of scripts. Pick another one to open it where you left it, or choose **New script** and say whether it is a series or one film. A film has no episodes.
- **Add an episode**, under the list of scenes, adds one at the end of a series with an empty scene in it. Above an episode are its title, **Rename episode** and **Move episode**, which puts it somewhere else in the series and numbers the others again. An episode without scenes also has **Delete episode**.
- A scene or an episode can be written before it has a place. **Add an unplaced scene** and **Add an unplaced episode** are in the list **Unplaced**, under the other scenes. They are written like any other, but **All**, the page count, the PDF of the series and everyone's line counts leave them out. **Move** or **Move episode** gives one its place, or takes it away again. A film has unplaced scenes too.
- Everything saves as you type, into the scene files in the script's `scenes` folder. Only the lines you change are rewritten. Closing the window saves first.
- **Enter** starts the next line, **Tab** changes what kind of line it is, and so do the buttons in the bar. `INT.`, `EXT.`, `CUT TO:` and an opening bracket under a name are recognised as you type.
- **Ctrl+Z** and **Ctrl+Shift+Z** undo and redo.
- **Rename**, **Move**, **Add scene after** and **Delete** are above each scene. The later scenes are renumbered. A move or a delete can be undone with the button in the message; a deleted scene's file is kept in `.backups/deleted/`.
- The file names of scenes and episodes never change, because other files point to them, so the file `episode-3.mdx` can be episode 4. The order is in each scene's `sceneNumber` and each episode's `episodeNumber`; `episode` says which episode a scene is in. A scene without a place has `unplaced` in the place of `sceneNumber`: its order in its episode or among the unplaced scenes. An episode without a place has no `episodeNumber`.
- The panel to the right of the page follows the cursor and has three tabs. **Scene** shows:
  - the character you are writing dialogue for: their lines in this scene, in each episode and in the series, the scenes before and after this one where they speak, and who they share the most scenes with. Each time a character speaks counts as one line. `(V.O.)` and `(CONT'D)` don't matter, and the names come from `dialogue_name` and `name` in the script's `characters` folder;
  - everyone else's lines in the scene;
  - the threads the scene touches, and the character's other open threads, with the scenes before and after this one that touch each of them. Click a thread to read its notes, or a scene number to go there.
  - what the scene does to a thread can be set here: **Add a thread** (an existing one or a new one), **add to this scene** on an open thread, and **Change** inside a thread, which also has **Remove**. Escape closes the form and puts the cursor back in the script. A removal can be undone with the button in the message.

  The other two are about whoever is speaking at the cursor, or someone picked under **Whose**, who stays there until you pick someone else or **Whoever is speaking**:
  - **Quotes** shows what their profile says about how they talk: the quotes, and then any part with "voice", "dialogue" or "speech" in its title. They can be selected and copied. **Add a quote** opens the form in their profile.
  - **Lines** shows everything they say, in the order of the script, with what they say together with others. Scenes without a place are at the end. Click a line to go to it in the script. The one at the cursor is marked.

  The panel needs a window at least 1350 pixels wide.
- **Characters**, in the bar, opens the profiles of the script's characters and locations next to the page. Whoever speaks in the scene is at the top of the list, and a name in the panel opens that profile too. Someone who speaks but has no profile gets one with a click. In a profile:
  - **Quote** keeps something they say, **Note** goes under Notes or under any other part of the profile, and **Relationship** is about another character. Each is added to its own section of the file (`## Quotes`, `## Notes`, `## Relationships`, or `## Key Relationships` if the file has that), which is made when it isn't there yet. More about the same relationship goes under the same name.
  - **Detail** fills in a fact at the top of the file, and checks it: an age has to be a whole number up to 150. Click a fact to change it, or empty the box to take it away. **Something else…** adds any other detail to `## Details`.
  - **Edit** under a section changes all of its text, and emptying it takes the section away.
  - Everything can be undone right after with **Undo**. Only the lines that change are written.
  - A form keeps what was typed until you press its button (**Add**, **Save** or **Make it**) or **Cancel**, also when the app closes. If a form with words in it was open when the app closed, it is open again the next time. The form for a thread does the same. If a section changed in its file while you had unsaved words for it, the form shows what the file says now before you save. The words are kept on this device only, in `~/.local/state/wready-script/drafts` (on a phone, `wReady/.drafts`).
  - The first change to a profile each day keeps the earlier version in `.backups/characters/<date>/` or `.backups/locations/<date>/`. When two devices changed the same profile, it shows what only the other version has and asks which one to keep.
- **Ideas**, next to **Characters**, is for anything that has no place yet. Write it down and press **Keep it**. The newest is at the top. Click an idea to edit or delete it, or to move it:
  - to a character or a location, there already or new, as a note or as something the character says;
  - to a thread: a new one, or the notes of one that is there, which are shown with the thread;
  - to a scene: as a note on one that is there, or as a new scene without a place, which starts with the words of the idea.

  It leaves the list once it is written there, and **Undo** right after puts both back. Each idea is a small file in the script's `ideas` folder, named after the time. When two devices changed the same one, both versions are in the list. The website doesn't show ideas.
- **Notes on a scene**: press **Note** beside the scene's title, or right-click the title. For a note on particular words, select them and press the **Note** button that appears. Noted words have a yellow background. The number of notes shows beside the title and in the list of scenes. Click it to read them, and click a note to edit or delete it, or to go to its words with **Show it in the script**. If the words have changed since, the note stays and says so. Notes are never in the script's text, the PDF or the website. Each one is a small file in the script's `notes` folder. Deleting a scene leaves its notes there, and undoing that brings them back with it.
- **Search** (Ctrl+F) finds words in the whole script, in every episode and in scenes without a place, and takes the place of the list of scenes while it is open. Capitals and curly quotes don't matter. With words selected, Ctrl+F looks for those.
  - The words are coloured in the script and listed under their scenes. Click one to put the cursor there, or go from one to the next with **Next** and **Previous** (Enter and Shift+Enter). Of a very common word the first 500 places are listed and coloured.
  - Under the scenes it lists the characters, locations, threads, ideas and notes on scenes that have the words. Click one to open it. A thread opens in the panel beside the first scene it is in.
  - **Replace…** gives a name another one everywhere. It only replaces whole words with the same capitals, or all in capitals as above a speech: a new name for `Mark` leaves "mark my words" and "Denmark" alone. Every place in the script is listed with a tick to take away, and so is each kind of note: titles and summaries, characters, locations, threads, ideas, notes on scenes, beats, plots, and scenes that were cut. It says so when the new name is in the script already. Words without a capital are only replaced in the script.
  - All the places change in one go, and the button in the message undoes them all, as long as none of those files changed since. A note on words that change stays with them. File names stay the same, and files that aren't `.md` or `.mdx` are left alone.
- **PDF** (Ctrl+P) saves what is in view in Downloads and opens it: US Letter, a title page, page numbers, `(MORE)` and `(CONT'D)`, and `*italics*` and `**bold**`. The page count in the bar is the PDF's.
- **Table read** saves copies of what is in view for people who read it aloud. Pick everyone one actor reads and press **Make this copy**: their speeches are highlighted, and their names are on the title page. **One for each character** makes a copy for everybody, in a folder in Downloads. Every copy has the same pages as the PDF of the script. Lines for two people at once, such as `BOB AND JIMMY`, are highlighted for both. Names count as one person when the character's profile lists them under "Name above their lines".
- The first change to a scene each day keeps the earlier version in `.backups/scenes/<date>/`. Threads and every other kind of file are kept the same way, such as in `.backups/threads/<date>/`.
- When a scene file changes elsewhere, such as on the other computer, the window shows the new text as soon as you return to it. If you both changed the same scene, it asks which version to keep.

Install or update it with `scripts/install-script-editor`, or `scripts/install-script-editor --to laptop` for another computer. It needs Rust to build and `webkit2gtk4.1` to run. It reads the wReady folder in `~/Projects`, or the one in `WREADY_DIR`.

Each thread is a file in the script's `threads` folder. Its `scenes` list says what a scene does to it: `setup`, `opens`, `advances`, `closes`, `reopens` or `dormant`, with the name of the beat and a note. A thread's title, description and payoff are written in its file. Edits to these files show in the panel when you return to the window.

The code is in `script-editor/`: Rust with Dioxus, except the typing area in `src/editor.js`. Run its tests there with `cargo test --features screens`. Without `--features screens` it leaves out the tests in `tests/screens.rs`, which use the app as you would: they press its buttons by name, fill in its boxes and look at the saved files, at the size of a computer and of a phone. They run on a screen nobody sees, with a small made-up script, and need `Xvfb` (`xorg-x11-server-Xvfb`). They use the desktop app, so they don't cover Android itself, such as its on-screen keyboard.

### wReady Script on Android

The same app, laid out for a phone. It works on its own copy of the script, in the `wReady` folder of the phone's storage, so it needs no connection.

- Tap the scene's name at the top for the list of scenes, the episodes, the script's title (which opens the list of scripts), **Save a PDF of what's in view** (in Downloads) and **Copies for a table read**. Tap **Panel** for what the desktop app has beside the page, **Characters** for the profiles of characters and locations, and **Ideas** to write something down. **Search** is at the top of the list of scenes. Tap something it found to go there; a row at the top then has **Previous**, **Next**, the way back to the list, and **Done**. For a note, press and hold the scene's title, or select words and tap **Note**. The back button closes what is open.
- While you type, the kinds of line, **Undo** and **Redo** are in a row above the keyboard.
- It saves as you type and when you leave the app, half-filled forms included, and shows changes from elsewhere when you come back.
- When a scene was changed on two devices before they could sync, Syncthing keeps both versions. The scene list says "two versions" and a banner above the scene lets you choose. The other one is kept in `.backups/versions/<date>/`. The desktop app does the same.

Install or update it with `scripts/install-phone-app`, on a phone connected with `adb`, or build it with `scripts/install-phone-app --build` and open the APK on the phone. It needs Android 11 or later and the permission to use all files, which it asks for. To put the script on the phone, sync `src/content` with `wReady/src/content` there, for instance with Syncthing.

Building needs the Android tools in `~/Android/Sdk`, Java 25, `dx` (Dioxus) and the Rust target `aarch64-linux-android`. What is different on Android is in `script-editor/android/`, `script-editor/src/phone.rs` and the last part of `src/style.css`.

### The editor in the browser

Open **wReady** from the app menu (or run `scripts/open-writer`). It starts the app on this computer if needed and opens the script editor at `http://localhost:5185/write/her-majestys-displeasure/episode-1`.

- `/write/<project>/<episode>` shows one episode as a continuous screenplay; `/write/<project>` shows the whole series. Scenes without a place are at `/write/<project>/unplaced`, when there are any.
- Everything saves as you type, into the scene files in the script's `scenes` folder. Only the lines you change are rewritten.
- **Enter** starts the next line, **Tab** changes what kind of line it is, and so do the buttons in the bar. `INT.`, `EXT.`, `CUT TO:` and an opening bracket under a name are recognised as you type.
- **Ctrl+Z** and **Ctrl+Shift+Z** undo and redo.
- **Print / PDF** gives a US-letter screenplay with a title page and page numbers.
- The first save of a scene each day keeps the earlier version in `.backups/scenes/<date>/`.
- If a scene file changes outside the editor, the editor asks which version to keep.

A new scene heading typed into the script stays in the scene file it was typed in. Saving works only while the app runs on your own computer, never on a published site.

Stop the app with `systemctl --user stop wready`. The code is in `src/utils/script/`, `src/pages/write/` and `src/pages/api/scenes/`; run its tests with `pnpm test`.

---

## Project Structure

```
writty/
├── context/                    # AI prompting guides and reference docs
│   ├── beat-breakdown-guide.md
│   ├── plot-breakdown-gpt.md
│   └── plots.md
├── public/
│   └── fonts/                  # Atkinson Hyperlegible (regular + bold)
├── script-editor/              # wReady Script, the desktop and Android app (Rust)
├── scripts/                    # One-off data enrichment scripts (run via pnpm)
│   ├── install-script-editor   # Builds wReady Script and puts it in the app menu
│   ├── install-phone-app       # Builds wReady Script for Android and installs it on a phone
│   ├── open-writer             # Starts the app and opens the script editor in the browser
│   ├── enrich-tmdb.ts          # Fetch TV show data from TMDB
│   ├── enrich-actors.ts        # Fetch actor data from TMDB
│   └── chords/
│       ├── generate_barre_chords.zsh
│       └── generate_open_chords.zsh
└── src/
    ├── collections.config.ts   # Card display config — source of truth for collection metadata
    ├── content.config.ts       # Zod schemas for all content collections
    ├── consts.ts               # Site-wide constants
    ├── components/             # Astro components
    │   ├── collection-cards/   # One card component per collection type
    │   ├── screenplay/         # Screenplay rendering components + CSS
    │   ├── songs/              # Song detail + chord components
    │   ├── chords/             # Chord analyser + creation form
    │   └── filters/            # Alpine.js-powered filter components
    ├── content/                # All MDX content, organised by collection
    │   ├── scripts/            # One folder per script, such as her-majestys-displeasure/ and roofdust/
    │   │   └── <script>/
    │   │       ├── about.mdx   # The script's title, kind and notes (the `projects` collection)
    │   │       ├── scenes/     # Screenplay scenes
    │   │       ├── episodes/   # Episode entries
    │   │       ├── characters/ # Character profiles
    │   │       ├── locations/  # Location entries
    │   │       ├── plots/      # Plot-level story structures
    │   │       ├── beats/      # Scene beat breakdowns
    │   │       ├── threads/    # What runs through several scenes, shown in wReady Script
    │   │       ├── ideas/      # Ideas without a place yet, only for wReady Script
    │   │       ├── notes/      # Notes on scenes, only for wReady Script
    │   │       └── cut-scenes/ # Scenes that were taken out of the script, kept in full
    │   ├── songs/              # Song entries with chord and structure data
    │   ├── chords/             # Individual chord voicings
    │   ├── albums/             # Album entries
    │   ├── poems/              # Poems
    │   ├── short-stories/      # Short stories
    │   ├── blog/               # Blog posts
    │   ├── actors/             # Actor profiles (TMDB-enriched)
    │   └── reviews/            # Reviews
    ├── pages/                  # Astro file-based routing
    ├── plugins/
    │   └── remark-screenplay.ts  # Custom remark plugin — parses shorthand prefixes into screenplay components
    └── utils/
        └── music/
            ├── musicTheory.ts  # Music theory constants and types
            └── musicTheory.md  # Human-readable reference for musicTheory.ts
```

---

## Content Collections

All content lives in `src/content/` as `.mdx` files. Screenplays are grouped by script, in `src/content/scripts/<script>/`; a file's ID leaves out the folder for its kind, so `roofdust/scenes/episode-1/s1-new-scene.mdx` is the scene `roofdust/episode-1/s1-new-scene`. Schemas are defined in `src/content.config.ts` using Zod. Display metadata (card labels, icons, link patterns) is configured separately in `src/collections.config.ts`.

### Screenplay Collections

| Collection | Description |
|---|---|
| `scenes` | Individual screenplay scenes, written in MDX with shorthand prefix syntax |
| `beats` | Scene beat breakdowns — one MDX file per beat, nested by project and scene |
| `episodes` | Episode-level entries with metadata (title, number, logline, tension data) |
| `characters` | Character profiles with arc notes and casting references |
| `locations` | Location entries used across scenes |
| `plots` | High-level plot structures |

### Music Collections

| Collection | Description |
|---|---|
| `songs` | Song entries with key, tempo, time signature, structure, and chord voicing references |
| `chords` | Individual chord voicings with fret/fingering data and diagram support |
| `albums` | Album entries linked to songs |

### Writing Collections

| Collection | Description |
|---|---|
| `poems` | Poems |
| `short-stories` | Short stories |
| `blog` | Blog posts, optionally grouped into series |

### Reference Collections

| Collection | Description |
|---|---|
| `actors` | Actor profiles enriched from TMDB, linked to characters |
| `reviews` | Film/TV/book reviews |

---

## Screenplay Plugin

`src/plugins/remark-screenplay.ts` is a custom remark plugin that parses shorthand prefixes in MDX into typed screenplay components. This allows scenes to be written in a readable shorthand format without manually wrapping every line in JSX.

The plugin transforms lines at parse time — the rendered output uses the components in `src/components/screenplay/`.

---

## APIs

The site includes a small number of server-side API endpoints (Netlify functions via Astro's SSR adapter) for interactive content creation.

See `api.md` for full documentation. Key endpoints:

- `GET /api/chords/search` — live chord search, used by the interactive chord selector
- `POST /api/chords/create` — creates a new chord MDX file
- `POST /api/songs/create` — creates a new song MDX file
- `POST /api/scenes/save` — saves a scene from the script editor (local only)

Writing chords and songs is disabled by default. Set `ALLOW_CHORD_WRITE=true` in `.env` to enable it.

---

## Data Enrichment Scripts

Run from the project root with pnpm:

```sh
# Fetch TV/film data from TMDB
pnpm run enrich:tmdb

# Fetch actor data from TMDB
pnpm run enrich:actors

# Run both in sequence
pnpm run tmdb
```

Chord generation scripts are in `scripts/chords/` and run via zsh.

---

## Commands

```sh
pnpm install        # Install dependencies
pnpm dev            # Start dev server at localhost:4321
pnpm build          # Build for production
pnpm preview        # Preview production build locally
```

---

## Environment Variables

```sh
# .env
ALLOW_CHORD_WRITE=true    # Enable chord/song form file writing (default: false)
```

---

## The Scripts

- *Her Majesty's Displeasure*: a six-part limited series. It is a dark political satire set in the late 1960s, following a fictional MI5 operation to surveil John Lennon. Beat breakdowns follow the rules defined in `context/beat-breakdown-guide.md`.
- *Roofdust*: a serial, episodic dramedy about a roofing crew. The cartoon, its scene scripts with camera moves and poses, and the full notes on the characters are in the separate Roofdust repo (`~/Roofdust`).

---

## Node Version

Requires Node >= 22.12.0 (see `package.json` `engines` field).