# To Do

## Pages

[x] - add poems slug
[x] - add short stories slug
[x] - add writings index page

## Simple shit

[x] - correct bar counts on songs index page on song cards
[ ] - add more songs
    [ ] - If I Had a Gun
    [x] - Almost There
    [x] - Think for Yourself
    [ ] - Please Remind Me
    [ ] - Take My Hand
    [ ] - Human
    [ ] - Throwin' My Time Away
    [x] - Cochranton
    [ ] - AI Ate My Homework
[ ] - implement search functionality for songs
[ ] - add audio player for song previews
[x] - create song detail pages with lyrics and chords
[ ] - add difficulty ratings to songs
[ ] - implement song filtering by genre/difficulty

## Blog shit

[ ] - add more nfl draft prospect articles
[ ] - add a series on learning typescript
[ ] - add a series on learning to play guitar
[ ] - add a series on learning to play piano
[ ] - add a series on music theory
[ ] - add a series on songwriting
[ ] - write about web development best practices
[ ] - create tutorials for Astro framework
[ ] - add content about music production
[ ] - write about creative writing techniques
[ ] - create a series on data structures and algorithms

## Roofdust

[x] - set up the script, with an empty first episode and the main crew as characters
[ ] - bring in scenes from the cartoon (~/Roofdust/Scenes) when Jon asks for one; none are copied yet

## Her Majesty's Displeasure

[x] - add all scenes to her majesty's displeasure
    [x] - episode 1
    [x] - episode 2
    [x] - episode 3
    [x] - episode 4
    [x] - episode 5
    [x] - episode 6
[ ] - add all beats to her majesty's displeasure
    [x] - episode 1
    [ ] - episode 2
    [ ] - episode 3
    [ ] - episode 4
    [ ] - episode 5
    [ ] - episode 6
[x] - add all characters to her majesty's displeasure
[x] - add all locations to her majesty's displeasure
[x] - add all episodes to her majesty's displeasure
[x] - script editor: a whole episode or the series as one script, saved as you type
[x] - script editor as a desktop app in Rust, with adding, moving, renaming and deleting whole scenes
[x] - script editor: line counts and threads beside the page
[x] - script editor: change what a scene does to a thread from the panel
[ ] - script editor: show threads across scenes: follow one thread in the scene list, and a map of the series (Jon said yes on 2026-12-30; after the ones above)
[x] - script editor: more than one script, with a list to switch and start new ones, and adding episodes
[x] - one folder per script in src/content/scripts/
[x] - script editor: profiles of characters and locations, with quotes, notes, details and relationships to add
[x] - script editor: tests that press the buttons by name (cargo test --features screens)
[x] - script editor: forms keep what was typed when the app closes
[x] - script editor: copies for a table read, with an actor's lines highlighted
[ ] - script editor: write scenes and episodes without a place, and place them later (Jon, 2026-12-30)
    [ ] - an "Unplaced" list for scenes that are in no episode yet; they don't count in the page count or the PDF
    [ ] - episodes with a title and no number until they are placed, and moving a whole episode
    [ ] - take the number and the title of an episode from its file (`episodeNumber`, `title`), not from the name `episode-3`
    [ ] - the website: scenes and episodes without a number
[ ] - script editor: "Ideas" next to Characters: write anything down first, move it to a character, scene or thread later (Jon, 2026-12-30)
[ ] - script editor: notes on a scene or a line that aren't in the script: long-press on the phone, right-click on a computer (Jon, 2026-12-30; how it works isn't decided)
[ ] - script editor: tabs in the panel beside the page: a character's saved quotes, and everything they say in order (Jon, 2026-12-30)
[ ] - script editor: search through the whole script, and replace a name everywhere (Jon, 2026-12-30)
[x] - script editor: Android app
[x] - script editor: put the Android app on Jon's phone and sync the script with Syncthing
[ ] - threads: write descriptions for the six threads that have none (finchley-characterization, institution-absurdity, institution-records, institution-surveillance, john-survival, ringo-thread)
[ ] - character stats on the website: count names exactly ("john" also counts Glyn Johns, "george" also counts George Martin)
[ ] - script editor: remove the browser version (/write) once the desktop app has proved itself
[ ] - script editor: put the version with table reads and forms that keep their text on Jon's phone (his phone was offline on 2026-12-30)
[x] - script editor: install the desktop app on the laptop (scripts/install-script-editor --to laptop)
[ ] - "A Cold, Hard Place" stays out for now (Jon, 2026-12-29), kept in its cut-scenes folder: maybe find a home for Ringo's "We used to laugh" and John's "playing the corpse for the cameras"
[ ] - scene pages: lines with *italics* show their a-/d- codes
[ ] - implement beat timeline visualization
[ ] - add character relationship diagrams
[ ] - create dialogue export functionality
[ ] - add scene continuity checking
[ ] - implement character arc tracking

## Technical Improvements

[ ] - merge the refactor/5-layer-architecture branch (song, review and writing forms) into main
[ ] - optimize site performance and loading speed
[ ] - implement dark mode toggle
[ ] - add RSS feed for blog content
[ ] - improve mobile responsiveness
[ ] - add sitemap generation
[ ] - implement SEO optimizations
[ ] - add analytics tracking
[ ] - create component documentation
[ ] - set up automated testing
[ ] - implement error handling and logging

## Content Management

[ ] - create content migration scripts
[ ] - implement content versioning
[ ] - add content scheduling system
[ ] - create content backup system
[ ] - implement content search across all collections
[ ] - add content tagging system
[ ] - create content analytics dashboard

## Chords

[ ] - enable chord form file writing functionality (set ALLOW_CHORD_WRITE=true)