Audiobookshelf
==============

An Audiobookshelf client for a radio running Community Firmware plus Standalone
Radio Apps (UE Smart Radio Toolkit). It browses the server, opens the books heard
recently at their saved position, and plays them through the firmware's own player
and Now Playing screen.

Install it from the Toolkit's **3rd party packages** card: copy
`audiobookshelf-1.0.0.zip` to the packages folder, select it and install. It
requires UE Smart Radio Toolkit 1.1.80 or newer and Standalone Radio Apps 1.0.21
or newer on the radio.

What it does
------------

- **Continue listening** is the first entry of the applet menu: it lists the books
  in progress, newest first, with author, percent and position, and opens the one
  picked at the track that contains its saved position. The preset key opens the
  same list (newest first), so a press costs one screen and no guessing.
- **Browse**: books A-Z, recently added, series (a series opens its books),
  authors (opens the author's books) and free-text search. Lists are ordered by
  the server where it honours the sort (`sort=media.metadata.title` for books,
  `sort=name` for authors and series — a bare `sort=title` is silently ignored)
  and by title on the device for search results. A book's screen offers Resume at
  <position>, Play from start and its details.
- **An audiobook is a queue of tracks.** Each audio file is handed to Standalone
  Radio's StreamPlayer as an ordinary "episode" station; when a track ends the
  next one is handed over. Forward/back on the device move within the book while
  a book is playing and are the stock keys otherwise.
- **The Now Playing screen is the stock one**: StreamPlayer publishes the station
  to Standalone Base, so the radio's own screen draws title, author, track number
  and the cover, and Pause/Stop/the knob work as they always do. `duration_ms`
  must be an integer — sbbase parses it with `strtoull` and answers
  `400 invalid_track` (leaving the screen empty) for a fractional value.
- **Play** while a book owns the audio resumes a pause, shows the screen while it
  runs, and continues from the position the player holds after a stop — the stock
  handler would restart the whole station, replaying the chapter.
- **Progress is written back** to `/api/session/<id>/sync` every 30 s, on a track
  change and when playback pauses or stops, so the phone app and the radio agree.

Settings (Settings > Audiobookshelf server, also the applet's own menu entry)
----------------------------------------------------------------------------
host, port, API key, library id (empty = the first book library), the preset key
that means "resume latest audiobook" (0 = none, 1–6), and whether the listening
position is reported back.

Preset keys
-----------

Hold a preset key while an Audiobookshelf screen is up and the key is bound to what
is on that screen:

- the **highlighted row's target** when it has one — a book, a series, one author,
  a book list, the recently played list;
- otherwise the **screen itself** — the browse menu, the search screen.

A short press then opens that binding. The settings screen lists the bindings; a
press on one clears it. Nothing is bound until you hold a key, so a fresh install
leaves the preset keys alone.

Three applets answer these keys on this radio and Framework asks them in this
order (by the magnitude of the listener priority):

| who | priority | what it does |
|---|---|---|
| Audiobookshelf | 0.1 | opens a binding, only while one is set (a hold needs its screen) |
| Subsonic | 0.5 | plays or stores one of its favourite lists |
| Standalone Radio | 100 | plays or stores a radio station |

So a bound key wins over a Subsonic favourite list and over the station in that
slot, and everything else behaves as before. Versions of this applet before the
bindings used a numeric setting, `resumePreset`; it is migrated to a binding for
the recently played list on first start.

Limits worth knowing
--------------------

- **Resume works inside a file, through a byte range.** The server's `file`
  endpoint honours `Range`, so a patched Standalone Radio was given two station
  fields: `rangeStart` (a byte offset to request) and `positionOffsetMs` (where in
  the file that byte is, added to the reported position). This applet turns the
  saved position into bytes with the file size from the item detail, and consumes
  the offset once so a later revisit of the same track starts at its beginning.
  A 3rd-party package cannot patch the Apps package, so an unpatched player does
  not advertise `SUPPORTS_RANGE`; the applet then falls back to starting the
  containing track at 0 and says so in the log. A byte offset from a time offset
  is exact for constant-bitrate files and slightly off for variable-bitrate ones;
  the decoder resynchronises on the next frame either way.
- **Native formats only**: MP3, FLAC (16-bit/48 kHz), AAC, AIFF, WAV and Ogg play
  directly. Books whose files this decoder cannot take (m4b/ALAC, Opus) are
  played through the server's HLS session, which is transcoded — that path starts
  at the beginning of the book and is not exercised by this library (all 7,108
  files here are MP3/Ogg).
- One API key, one server, one library: no per-user accounts, no podcast
  libraries, no ebook support.

Files
-----

| File | Role |
|---|---|
| `AudiobookshelfMeta.lua` | manifest: services, Home and Settings entries, defaults |
| `AudiobookshelfApplet.lua` | the applet: API, browsing, the track queue, progress |
| `strings.txt` | UI strings (token, then `\t<LANG>\t<text>` lines — the leading tab matters) |

API calls used: `GET /api/libraries`, `GET /api/libraries/:id/items`,
`/series`, `/authors`, `/search`, `GET /api/items/:id`,
`GET /api/authors/:id?include=items` (an author's books: neither the item query's
author filter nor a search by name returns them on server 3.0.1),
`POST /api/items/:id/play` (`forceDirectPlay`), `GET /api/me`,
`GET /api/me/items-in-progress`, `POST /api/session/:id/sync`, and the streams
`GET /api/items/:id/file/:ino?token=<key>` (the player sends no headers, so the
key rides in the query; Range is supported by the server even though the radio
does not use it).