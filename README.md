# wavemelo

Ultra-lightweight Discord music bot written in Rust. Audio is streamed through
a **Lavalink v4** node (with **LavaSrc** and the **youtube-plugin**), so the
bot itself only speaks the Lavalink and Discord gateway protocols — no local
yt-dlp, no Opus decoding, and no separate audio process inside the bot.

YouTube playback works **without a Google OAuth login**: a self-hosted
`yt-cipher` sidecar handles signature/n-parameter deciphering for the plugin,
and a `yt-potoken` sidecar mints credential-free Proof-of-Origin tokens.

## Features

- Slash commands via Poise with ephemeral, safe error replies
- `/ping`, `/join`, `/leave`, `/play`, `/skip`, `/stop`, `/queue`
- URL or YouTube search input, including non-Latin text such as Thai and CJK
- Playlists and albums, capped at 200 queued tracks per guild
- Unicode-safe truncation and markdown-safe embeds
- Per-guild operation locks to serialize playback transitions
- Smart 180-second auto-leave when alone or idle, with a `/247` override
- `/autoplay` related-track engine with YouTube Mix resolution and history dedup
- `/lyrics` lookups via the keyless LRCLIB service, with multi-embed chunking
- `/help` command overview grouped by category
- JSON structured logs through `RUST_LOG`
- Graceful shutdown on SIGINT/SIGTERM
- Docker Compose deployment with a health-checked Lavalink node
- Zero-OAuth YouTube playback via private `yt-cipher` and `yt-potoken` sidecars

## Architecture

```
Discord Gateway ──► serenity (poise)
   │                      │
   │ voice state/server   │ slash commands
   ▼                      ▼
lavalink-rs ──► Lavalink v4 node ──► Discord voice servers
                     │        │
                     │        ├── yt-cipher (internal sidecar: deciphers
                     │        │            YouTube signature / n-parameter)
                     │        └── yt-potoken (internal sidecar: mints
                     │                     Proof-of-Origin tokens)
                     ├── youtube-plugin (YouTube / YouTube Music)
                     └── LavaSrc (Spotify, Apple Music, Deezer… off by default)
```

- The bot forwards `VOICE_STATE_UPDATE` / `VOICE_SERVER_UPDATE` gateway
  events to lavalink-rs, which assembles the voice connection info.
- `/join` and `/play` create a Lavalink *player context* per guild; the
  built-in queue auto-advances and stops when empty.
- `/stop` clears the queue and stops the track while staying connected;
  `/leave` deletes the player and disconnects.

## Zero-OAuth YouTube playback

YouTube clients differ sharply in what they can do without an account. Measured
on the deployment IP with 10 paced loads each, only `MWEB` reliably returned a
playable stream (10/10); `WEB` and `TVHTML5_SIMPLY` resolved 1/10, while
`WEBEMBEDDED` resolved none and `ANDROID_VR` demanded a sign-in ("This video
requires login"). `MUSIC` is metadata/search only and reports no format support.

wavemelo avoids account login entirely:

1. `lavalink/application.yml` lists clients in the order that actually resolves
   streams here — `MWEB`, `WEB`, `TVHTML5_SIMPLY` — with `MUSIC` retained for
   search and playlists but pinned to `playback: false`. Clients that require a
   credential or resolve nothing are not listed. See
   [`docs/releases/v0.14.4.md`](docs/releases/v0.14.4.md) for the measurements
   and the reasoning behind the order.
2. A private `yt-cipher` service runs on the internal Docker network. Lavalink
   calls it through the documented `plugins.youtube.remoteCipher` config, so
   deciphering happens locally — no Google account, no public API.
3. A private `yt-potoken` sidecar mints Proof-of-Origin tokens with BotGuard on
   the stack's own egress IP. It needs no Google account, no OAuth client and no
   manually pasted credential, which is what the archived
   `iv-org/youtube-trusted-session-generator` the plugin docs still reference
   would have required. `pot-init` renders `plugins.youtube.pot` from a fresh
   pair before the node starts, and `pot-refresh` re-mints every 30 minutes and
   hot-swaps the pair through the plugin's documented `POST /youtube` route,
   because `youtube-source` 1.18.2 reads `pot` only at boot.

### What the PO Token does and does not change here

The token is real and reaches YouTube: the node logs `Applying poToken and
visitorData to WEB & WEBEMBEDDED client` and the playback URLs carry `pot=`.
It takes effect, however, only on those two clients — `youtube-source` applies
it to exactly `WEB` and `WEBEMBEDDED` — and on this IP it does **not** unlock
Opus. A same-node A/B with everything else held fixed:

| `WEB` client, 10 paced tracks | with `pot` | without `pot` |
| --- | --- | --- |
| Streams resolved | 1/10 | 1/10 |
| Formats offered | SABR only | SABR only |

`WEB`'s one playable stream is muxed `itag=18` either way, so the token buys no
format and no capacity here; YouTube serves the `web` client SABR-only from this
egress IP. The sidecar is kept because it costs little and removes the
"Sign in to confirm you're not a bot" class of failure the moment YouTube
starts offering real formats to `WEB` again — not because it improved anything
today. Audio therefore remains muxed `itag=18` via `MWEB`, as in 0.14.3.

The audio-codec consequence is deliberate: `TVHTML5_SIMPLY` is the only client
that ever returned Opus (`itag=251`, `audio/webm`) here, and it managed that for
1 of 20 tracks before "Sign in to confirm you're not a bot" blocked the rest.
Leading with it raised median stream-open latency from 891 ms to 1477 ms
(one sample took 12.2 s) for one Opus track in twenty, so it stays a fallback
rather than the head of the list.

## Prerequisites

- Rust `1.100.0` with `rustfmt` and `clippy` (pinned in `rust-toolchain.toml`)
- A running **Lavalink v4.2.2** node (`docker compose up` provides one)
- Docker with Compose v2 and network access on first build (the pinned
  `yt-cipher` image is built from its upstream Git repository)
- A Discord bot application with:
  - `bot` and `applications.commands` OAuth2 scopes
  - `Connect` and `Speak` voice permissions
  - Gateway intents: **Server Guilds** and **Guild Voice States**
    (no privileged Message Content intent)

## Configuration

Copy `.env.example` to `.env` and fill in the values:

| Variable | Required | Description |
| --- | --- | --- |
| `DISCORD_TOKEN` | yes | Bot token from the Discord Developer Portal |
| `DISCORD_GUILD_ID` | no | Dev guild for instant command registration |
| `LAVALINK_HOST` | no | Node hostname (default `127.0.0.1`; `lavalink` in compose) |
| `LAVALINK_PORT` | no | Node port (default `2333`) |
| `LAVALINK_PASSWORD` | no | Node password (default `youshallnotpass`) |
| `LAVALINK_SECURE` | no | `true` for TLS/WSS connections (default `false`) |
| `POT_REFRESH_INTERVAL` | no | Seconds between PO Token re-mints in compose (default `1800`) |
| `RUST_LOG` | no | Log filter (default `info,wavemelo=debug`) |

Secrets are read at runtime only: `.env` is git-ignored, `AppConfig` redacts
tokens and passwords in its `Debug` output, and user-facing error messages
never contain internal details.

## Running

### Docker Compose (recommended)

```sh
cp .env.example .env   # fill in DISCORD_TOKEN and LAVALINK_PASSWORD
docker compose up --build -d
docker compose logs -f bot
```

Compose runs six services on an internal network:

- `yt-cipher` — built from pinned upstream commit `91d55a2`, listens on 8001
  **inside the network only** (no host port), no API token needed.
- `yt-potoken` — pinned by image digest, mints `poToken`/`visitorData` pairs on
  the stack's egress IP. **No host port**: the endpoint is unauthenticated by
  design, so it stays reachable only from the bridge network.
- `pot-init` — one-shot renderer. Mints a pair, adds `plugins.youtube.pot` to a
  copy of `lavalink/application.yml`, and exits 0 either way, so a failed mint
  degrades to "no token" instead of blocking startup.
- `pot-refresh` — re-mints every 30 minutes and hot-swaps the pair via the
  plugin's `POST /youtube` route, since the plugin reads `pot` only at boot.
- `lavalink` — the audio node, health-checked via a TCP probe on port 2333,
  depending on `yt-cipher`, `yt-potoken` and the completed `pot-init`; uses
  `LAVALINK_SERVER_PASSWORD` env override.
- `bot` — this application, starting only after Lavalink is healthy.

The node's port is published on host loopback only (`127.0.0.1:2333`) so a
local `cargo run` can reach it; it is never exposed to the LAN.

Rendered config is shared through the `lavalink-config` volume: `pot-init`
writes it and Lavalink copies it into place before `exec`ing the image's own
`java -jar`. A named volume can only mount at a directory, and mounting one
over `/opt/Lavalink` would shadow the node's 100 MB jar.

Memory footprint, measured over a 37-minute steady state on a 2 GiB host:

| Service | Resident memory |
| --- | --- |
| `bot` | ~4 MiB |
| `lavalink` | ~300 MiB |
| `yt-cipher` | ~230 MiB |
| `yt-potoken` | ~110 MiB (≈134 MiB peak during a cold mint) |
| `pot-refresh` | ~33 MiB |
| `pot-init` | exits after a few seconds |

The two PO Token services add roughly 145 MiB steady-state on top of 0.14.3.
If you would rather not pay that, delete `yt-potoken`, `pot-init` and
`pot-refresh` and let Lavalink mount `./lavalink/application.yml` directly —
nothing else depends on them, and no code changes are required.

Plugin jars download into the container on first start and re-download if the
container is re-created. Extra sources (Spotify, Deezer, …) are disabled by
default; enable them manually in `lavalink/application.yml` per the LavaSrc
README once you have credentials.

### Local development

```sh
docker compose up lavalink -d   # also starts yt-cipher, yt-potoken and pot-init
cargo run
```

## Pre-built Binaries & GHCR Docker Image

Pushing a `v*.*.*` tag runs the release workflow, which publishes platform
archives on GitHub Releases and pushes a tagged image to GitHub Container
Registry. The bot binary still needs a running Lavalink v4 node; the image
contains only the bot.

### Docker image

```sh
docker pull ghcr.io/prxmel4/wave-melo:latest

# Or pin an exact version (tags: 0.15.0, 0.15, latest):
docker pull ghcr.io/prxmel4/wave-melo:0.15.0
```

To deploy it with Compose, edit `docker-compose.yml` and replace the `bot`
service's `build: .` with:

```yaml
    image: ghcr.io/prxmel4/wave-melo:latest
```

Then pull and start:

```sh
docker compose pull bot
docker compose up -d
```

> **First publish:** GitHub creates the GHCR package as private. To allow
> anonymous `docker pull`, set the package visibility to public in its package
> settings. Otherwise authenticate first (`docker login ghcr.io`) with a token
> that has `read:packages`.

The workflow attaches assets to the existing release for the tag, replacing
same-named files but never rewriting the release notes. Re-running it is safe:
use **Actions → Release → Run workflow** and pass the tag to rebuild a release
that already exists (the tag must be pushed first). Tags containing a
pre-release suffix such as `v0.15.0-beta.1` are published as GitHub
pre-releases and do not move the `latest` container tag.

### Binaries

Download the archive for your platform from the
[latest release](https://github.com/prxmel4/wave-melo/releases/latest):

| Platform | Asset |
| --- | --- |
| Linux x86_64 | `wavemelo-v0.15.0-linux-x86_64.tar.gz` |
| Windows x86_64 | `wavemelo-v0.15.0-windows-x86_64.zip` |

Each archive is paired with a `.sha256` checksum. Verify it before running:

```sh
# Linux
sha256sum -c wavemelo-v0.15.0-linux-x86_64.tar.gz.sha256

# Windows (PowerShell)
Get-FileHash .\wavemelo-v0.15.0-windows-x86_64.zip -Algorithm SHA256
```

## Commands

| Command | Description |
| --- | --- |
| `/ping` | Gateway and HTTP latency check |
| `/play <query>` | Play a URL or search YouTube; queues when busy |
| `/skip` | Skip the current track |
| `/stop` | Stop playback and clear the queue (stays connected) |
| `/volume <0..150>` | Set playback volume (100 = default level) |
| `/pause` | Pause the current track (same voice channel required) |
| `/resume` | Resume a paused track (same voice channel required) |
| `/seek <position>` | Seek to `90`, `01:30`, or `00:01:30` seconds |
| `/nowplaying` | Show track, position, volume, loop, filter, and status |
| `/loop <off\|track\|queue>` | Set repeat mode for this guild |
| `/filter <preset>` | Apply bassboost, nightcore, vaporwave, 8d, karaoke, or clear |
| `/247` | Toggle 24/7 mode (suppresses the 180-second auto-leave) |
| `/autoplay` | Toggle autoplay of related tracks when the queue runs out |
| `/queue` | Show the current track and the first page of queued tracks |
| `/queueremove <index>` | Remove a queued track by its 1-based position |
| `/queuejump <index>` | Play a queued track immediately |
| `/queuemove <from> <to>` | Move a queued track to a new position |
| `/queueclear` | Remove all queued tracks |
| `/shuffleq` | Randomize upcoming tracks (loop mode must be off) |
| `/history` | Show recently played tracks for this guild |
| `/lyrics [query]` | Show lyrics for the current track or `Artist - Title` |
| `/join` | Join your current voice channel |
| `/leave` | Leave voice and clear the queue |
| `/help` | List every command grouped by category |

All bot-controlled replies and embeds are in English. Track titles, artist
names, lyrics, and user-supplied queries keep their original language.

`/loop` offers built-in autocomplete. `/play` suggests up to five recently
played titles without contacting external services.

`/nowplaying` includes buttons for pause/resume, skip, stop, and volume steps.
Controls require the same voice channel and expire automatically when the
track changes; use `/nowplaying` again for fresh controls.

## Auto-leave and 24/7 mode

The bot leaves voice automatically after **180 seconds** of inactivity:

- **Alone in the channel** — countdown runs regardless of playback state.
- **Listeners present but idle** — countdown runs only when no track is
  playing and the queue is empty.

The countdown is cancelled immediately when a listener joins, a new track
starts, or `/247` is enabled. Use `/247` to keep the bot connected even when
idle; toggle it again to restore auto-leave.

## Autoplay

When autoplay is enabled and a track finishes naturally with an empty queue
and loop mode off, wavemelo resolves a related track in the background:

1. The finished track's YouTube ID seeds a **Mix playlist**
   (`https://www.youtube.com/watch?v=<id>&list=RD<id>`).
2. If the Mix yields nothing new, a `ytsearch:` query built from the track's
   title and artist is used as a fallback.

Candidates are deduplicated against the last 20 played track identifiers, so
the seed video and recently played songs are never replayed. Resolution runs
in a cancellable background task: `/play`, `/skip`, `/stop`, `/leave`, or a
forced disconnect aborts it immediately. After three consecutive failures
autoplay pauses itself until re-enabled with `/autoplay`.

## Lyrics

`/lyrics` fetches lyrics from [LRCLIB](https://lrclib.net), a keyless public
service — no credentials or API keys are required.

- With no argument, the command uses the currently playing track's title and
  artist; otherwise pass a query, and `Artist - Title` is split automatically.
- YouTube metadata is cleaned before lookup: `VEVO` and ` - Topic` channel
  suffixes are dropped, and upload decorations such as `(Visualizer)`,
  `(Official Video)`, `(Official Audio)`, and `[Lyrics]` are removed from
  titles. When the exact lookup misses, `/lyrics` retries LRCLIB's search
  endpoint with the cleaned title alone.
- Plain lyrics are preferred; synced lyrics are used as a fallback with
  `[MM:SS.xx]` timestamps stripped, so the original language is preserved.
- Long lyrics are split into up to ten embeds, each inside Discord's
  description limit, with the source attributed in the footer.
- Requests use an 8-second timeout and a shared connection pool; `404` shows a
  friendly "not found" reply and `429` asks the user to retry shortly.

`/help` lists every command grouped by category, generated from the live poise
registry so it never drifts from the registered slash commands.

## Development

Quality gates used by CI:

```sh
cargo fmt --all
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```

- Lavalink config lives in `lavalink/application.yml` (plugins, sources,
  remote cipher, timeout tuning); the password is overridden via environment
  in `docker-compose.yml`.
- Release verification notes are collected in `docs/RELEASE.md`.
