<div align="center">

# wavemelo

A small, fast Discord music bot in Rust — the bot speaks Discord and Lavalink, nothing else.

[![Latest release](https://img.shields.io/github/v/release/prxmel4/wave-melo?style=flat-square)](https://github.com/prxmel4/wave-melo/releases/latest)
[![CI](https://img.shields.io/github/actions/workflow/status/prxmel4/wave-melo/ci.yml?branch=main&label=ci&style=flat-square)](https://github.com/prxmel4/wave-melo/actions/workflows/ci.yml)
[![Rust 1.100.0](https://img.shields.io/badge/rust-1.100.0-orange?style=flat-square&logo=rust)](rust-toolchain.toml)
[![License: MIT](https://img.shields.io/github/license/prxmel4/wave-melo?style=flat-square)](LICENSE)
[![GHCR](https://img.shields.io/badge/ghcr.io-wave--melo-2496ED?style=flat-square&logo=docker&logoColor=white)](https://github.com/prxmel4/wave-melo/pkgs/container/wave-melo)

[Features](#overview) · [Architecture](#architecture) · [Quick Start](#quick-start) · [Commands](#commands) · [Configuration](#configuration) · [Development](#development)

</div>

---

## Overview

wavemelo is a Discord music bot whose own process does almost nothing: it receives slash
commands, tracks voice state, and forwards playback to a **Lavalink v4** node. There is no
yt-dlp subprocess, no Opus encoder, and no audio pipeline inside the bot — decoding and
streaming are Lavalink's job.

- **Rust + Tokio + Serenity/Poise** — one small binary, `current_thread` runtime, JSON logs.
- **Lavalink v4 backend** — `youtube-source` for playback plus LavaSrc for optional extra sources.
- **Zero-OAuth YouTube** — self-hosted `yt-cipher` and `yt-potoken` sidecars, no Google account.
- **Pre-built Linux/Windows binaries and a GHCR image**, with SHA-256 checksums on every archive.
- **129 unit tests** plus `rustfmt` and `clippy -D warnings` gates in CI.

Playback state is per guild: a Lavalink player context, a bounded 200-track queue, loop modes,
filters, autoplay, and a 180-second inactivity timer with a `/247` override.

## Architecture

```mermaid
flowchart LR
    subgraph discord["Discord"]
        direction TB
        users["Users"]
        gateway["Gateway"]
        voice["Voice servers"]
    end

    bot["wavemelo<br/>Rust · Serenity + Poise"]

    subgraph node["Lavalink 4.2.2"]
        direction TB
        lavalink["Lavalink node"]
        youtube["youtube-source 1.18.2"]
        lavasrc["LavaSrc 4.8.3<br/>disabled by default"]
    end

    cipher["yt-cipher<br/>signature + n-param"]
    potoken["yt-potoken<br/>PO Token mint"]
    refresh["pot-refresh<br/>re-mint every 30 min"]

    users -->|"slash commands"| bot
    bot <-->|"gateway events"| gateway
    bot -->|"REST + WebSocket"| lavalink
    lavalink --> youtube
    lavalink -.-> lavasrc
    youtube -->|"remoteCipher"| cipher
    youtube -->|"poToken"| potoken
    refresh -->|"POST /youtube"| lavalink
    lavalink -->|"Opus over UDP"| voice
```

The bot forwards `VOICE_STATE_UPDATE` and `VOICE_SERVER_UPDATE` events to `lavalink-rs`, which
assembles the voice connection for the node. `/play` creates the player context on demand;
`/stop` clears the queue but stays connected, `/leave` deletes the player and disconnects.

## Quick Start

**Requirements**

- Docker with Compose v2 for the recommended path, or Rust [`1.100.0`](rust-toolchain.toml) to build.
- A Discord application with the `bot` and `applications.commands` scopes, the **Connect** and
  **Speak** voice permissions, and the **Guilds** and **Guild Voice States** gateway intents.
  No privileged intents are used.
- A Lavalink v4 node. The bot binary is only the client — Compose provides the rest.

### Option A — Docker Compose (recommended)

```sh
git clone https://github.com/prxmel4/wave-melo.git
cd wave-melo
cp .env.example .env          # set DISCORD_TOKEN and LAVALINK_PASSWORD
docker compose up -d
docker compose logs -f bot
```

The first start builds two images: the bot from the local `Dockerfile`, and `yt-cipher` from a
pinned upstream commit, so it needs network access to GitHub. Afterwards, to run the published
image instead of a local build, replace `build: .` in the `bot` service with:

```yaml
    image: ghcr.io/prxmel4/wave-melo:latest
```

```sh
docker compose pull bot
docker compose up -d
```

Need only the audio stack (for a local `cargo run`)? `docker compose up -d lavalink` starts the
node and its dependencies — `yt-cipher`, `yt-potoken`, and `pot-init` — and publishes
`127.0.0.1:2333`. `pot-refresh` starts only with the full stack, since it depends on a healthy
node.

### Option B — Pre-built binaries

Current release: [`v0.14.4`](https://github.com/prxmel4/wave-melo/releases/latest).

| Platform | Asset |
| --- | --- |
| Linux x86_64 | `wavemelo-v0.14.4-linux-x86_64.tar.gz` |
| Windows x86_64 | `wavemelo-v0.14.4-windows-x86_64.zip` |

Each archive ships with a matching `.sha256` file. Verify before running:

```sh
# Linux
sha256sum -c wavemelo-v0.14.4-linux-x86_64.tar.gz.sha256
tar -xzf wavemelo-v0.14.4-linux-x86_64.tar.gz

# Windows (PowerShell)
Get-FileHash .\wavemelo-v0.14.4-windows-x86_64.zip -Algorithm SHA256
# compare with the hash in wavemelo-v0.14.4-windows-x86_64.zip.sha256
```

Then start any Lavalink v4 node — the Compose file here provides one
(`docker compose up -d lavalink`) — and run the binary with your `.env` in the working directory,
or with `DISCORD_TOKEN`, `LAVALINK_HOST`, `LAVALINK_PORT`, and `LAVALINK_PASSWORD` set in the
environment. The archive contains the bot only; Lavalink is still required.

### Option C — Build from source

The toolchain is pinned in `rust-toolchain.toml` (`1.100.0` with `rustfmt` and `clippy`), so
`rustup` installs the right one automatically.

```sh
git clone https://github.com/prxmel4/wave-melo.git
cd wave-melo
cp .env.example .env          # set DISCORD_TOKEN and LAVALINK_PASSWORD
cargo build --release --locked
docker compose up -d lavalink
./target/release/wavemelo
```

## Commands

All commands are guild-only slash commands. Replies and embeds are in English; track titles,
artist names, lyrics, and queries keep their original language.

**Playback**

| Command | Description |
| --- | --- |
| `/play <query>` | Play a URL or search YouTube; queues when something is already playing |
| `/skip` | Skip the current track and play the next queued track |
| `/stop` | Stop playback and clear the queue, staying in the voice channel |
| `/pause` | Pause the current track (same voice channel required) |
| `/resume` | Resume a paused track (same voice channel required) |
| `/seek <position>` | Seek to `90`, `01:30`, or `00:01:30` |
| `/volume <0-150>` | Set playback volume, where `100` is the default level |
| `/now_playing` | Show track, position, volume, loop mode, and filter, with control buttons |
| `/loop_mode <mode>` | Set the guild's repeat mode to `off`, `track`, or `queue` (autocompleted) |
| `/filter <preset>` | Apply `bassboost`, `nightcore`, `vaporwave`, `8d`, `karaoke`, or `clear` |
| `/autoplay` | Toggle related-track playback when the queue runs out |

**Queue**

| Command | Description |
| --- | --- |
| `/queue` | Show the current track and the first page of queued tracks |
| `/queueremove <index>` | Remove a queued track by its 1-based position |
| `/queuejump <index>` | Play a queued track immediately |
| `/queuemove <from> <to>` | Move a queued track to a new position |
| `/queueclear` | Remove all queued tracks; the current track keeps playing |
| `/shuffleq` | Randomize upcoming tracks (loop mode must be off) |
| `/history` | Show the most recently started tracks for this guild |

**Voice and utility**

| Command | Description |
| --- | --- |
| `/join` | Join your current voice channel |
| `/leave` | Leave voice and clear the queue |
| `/247` | Toggle 24/7 mode, which suppresses the 180-second auto-leave |
| `/ping` | Check gateway and HTTP latency |
| `/lyrics [query]` | Lyrics for the current track, or an `Artist - Title` query |
| `/help` | List every command grouped by category, generated from the live registry |

`/now_playing` buttons (pause/resume, skip, stop, volume steps) require the same voice channel
and expire when the track changes; run `/now_playing` again for fresh controls. `/queue` is
paginated at 10 rows per page, and `/play` suggests up to five recently played titles without
calling any external service.

## Configuration

Copy `.env.example` to `.env` — it is git-ignored. Secrets are read at runtime only; the config
struct redacts tokens and passwords in its `Debug` output, and user-facing errors never include
internal details.

| Variable | Required | Default | Description |
| --- | --- | --- | --- |
| `DISCORD_TOKEN` | Yes | — | Bot token from the Discord Developer Portal |
| `DISCORD_GUILD_ID` | No | empty | Guild for instant command registration; empty registers globally |
| `LAVALINK_HOST` | No | `127.0.0.1` | Lavalink hostname or IP (`lavalink` inside Compose) |
| `LAVALINK_PORT` | No | `2333` | Lavalink port |
| `LAVALINK_PASSWORD` | No | `youshallnotpass` | Node password; replace it in any real deployment |
| `LAVALINK_SECURE` | No | `false` | Use TLS/WSS; accepts `true`/`1`/`yes` and `false`/`0`/`no` |
| `RUST_LOG` | No | `info,wavemelo=debug` | `tracing-subscriber` filter directive for JSON logs |

Compose interpolates `${DISCORD_TOKEN:?...}` and `${LAVALINK_PASSWORD:?...}`, so both must be
present in `.env` when deploying with `docker-compose.yml`, even though the binary itself
defaults the password.

## Operations

<details>
<summary><strong>Zero-OAuth YouTube playback and the PO Token sidecar</strong></summary>

<br>

YouTube is served by `youtube-source` 1.18.2 with this client order, chosen from measurements on
the deployment IP rather than the plugin default:

```yaml
clients: [MWEB, WEB, TVHTML5_SIMPLY, MUSIC]   # MUSIC is pinned to playback: false
```

`MUSIC` is kept for search and playlist metadata only. Clients that demand a sign-in or resolved
nothing (`ANDROID_VR`, `WEBEMBEDDED`) are not listed.

**Deciphering.** `yt-cipher` runs on the internal bridge network and is built from pinned
upstream commit `91d55a2`. Lavalink calls it through `plugins.youtube.remoteCipher`, so
signature and n-parameter solving happen locally with no Google account and no public API. The
service has no `API_TOKEN` and publishes no host port.

**PO Token minting.** `yt-potoken` runs
`brainicism/bgutil-ytdlp-pot-provider:2.0.2` pinned by digest and mints `{poToken, visitorData}`
pairs with BotGuard on the stack's own egress IP. The endpoint is unauthenticated by design, so
it has no published port. Two helpers use it:

- `pot-init` mints one pair before the node starts and writes `plugins.youtube.pot` into the
  shared `lavalink-config` volume. It exits `0` either way, so a provider outage degrades to
  "no token" instead of blocking startup.
- `pot-refresh` re-mints every 30 minutes (`POT_REFRESH_INTERVAL`, seconds, default `1800`) and
  hot-swaps the pair through the plugin's `POST /youtube` route, because the plugin reads `pot`
  only at boot.

**What the token does and does not change.** The token is real and reaches playback URLs, but
`youtube-source` applies it only to `WEB` and `WEBEMBEDDED`. On the measured IP those clients are
served SABR-only, so a same-node A/B of ten paced tracks resolved **1/10 with `pot` and 1/10
without** — and audio remains muxed `itag=18` (MP4/AAC) via `MWEB`. The sidecar is kept as
insurance against the "Sign in to confirm you're not a bot" failure class, not because it
improves formats today. `TVHTML5_SIMPLY` is the only client that ever produced Opus
(`itag=251`) here, for 1 of 20 tracks, and leading with it cost ~600 ms of median latency and a
12.2 s outlier, so it stays a fallback. See
[`docs/releases/v0.14.4.md`](docs/releases/v0.14.4.md) for the raw measurements.

**Cost.** Measured resident memory on a 2 GiB host over a 37-minute steady state:

| Service | RSS |
| --- | --- |
| `bot` | ~4 MiB |
| `lavalink` | ~300 MiB |
| `yt-cipher` | ~230 MiB |
| `yt-potoken` | ~110 MiB (≈134 MiB peak during a cold mint) |
| `pot-refresh` | ~33 MiB |
| `pot-init` | exits after a few seconds |

The two PO Token services add roughly 145 MiB. To opt out, delete `yt-potoken`, `pot-init`, and
`pot-refresh` from `docker-compose.yml` and mount `./lavalink/application.yml` into the node
directly. Nothing else depends on them and no code changes are required.

</details>

<details>
<summary><strong>Compose topology, ports, and the rendered config volume</strong></summary>

<br>

| Service | Role | Exposed to host |
| --- | --- | --- |
| `yt-cipher` | Remote decipher on `:8001` | No |
| `yt-potoken` | PO Token provider on `:4416` | No |
| `pot-init` | One-shot config renderer | No |
| `pot-refresh` | Periodic re-mint and hot-swap | No |
| `lavalink` | Audio node, TCP health check on `:2333` | `127.0.0.1:2333` |
| `bot` | This application | No |

`lavalink` starts only after `yt-cipher`, a healthy `yt-potoken`, and a completed `pot-init`; the
bot starts only after Lavalink's health check passes. The node port is published on loopback
only, so a local `cargo run` can reach it without exposing it to the LAN — remove that publish
for a remote-only deployment.

The rendered config travels through the `lavalink-config` named volume. A named volume can only
mount at a directory, and mounting one over `/opt/Lavalink` would shadow the node's jar, so the
entrypoint copies the file into place before `exec`ing the image's own `java -jar`. Plugin jars
download into the container layer on first start and re-download if the container is re-created.
Spotify, Apple Music, Deezer, and the other LavaSrc sources are disabled until credentials are
configured in `lavalink/application.yml`.

</details>

<details>
<summary><strong>Release pipeline and GHCR image tags</strong></summary>

<br>

Pushing a `v*.*.*` tag runs [`.github/workflows/release.yml`](.github/workflows/release.yml).
The same workflow can be dispatched manually with a tag input; the tag must already exist on
`origin`.

**Binary job.** Builds `x86_64-unknown-linux-gnu` and `x86_64-pc-windows-msvc` with the pinned
`1.100.0` toolchain, packages `wavemelo-<tag>-linux-x86_64.tar.gz` and
`wavemelo-<tag>-windows-x86_64.zip`, and writes a `.sha256` next to each. Publishing fails unless
exactly two archives, each with a checksum, are present. Assets are attached to the existing
release for the tag.

**Docker job.** Builds `Dockerfile` with buildx and pushes
`ghcr.io/prxmel4/wave-melo` with three semver tags: `X.Y.Z`, `X.Y`, and `latest`. A pre-release
tag such as `v0.15.0-beta.1` is published as a GitHub pre-release and does not move `latest`.
Re-running the workflow replaces same-named assets without rewriting release notes.

The image contains only the bot binary; it still needs a running Lavalink v4 node. GitHub creates
the GHCR package as private on first publish — set its visibility to public for anonymous pulls,
or authenticate with a token that has `read:packages`.

</details>

## Development

```sh
cargo fmt --all                                     # format
cargo check --all-targets --locked                  # compile every target
cargo clippy --all-targets --locked -- -D warnings  # lint gates
cargo test --locked                                 # 129 unit tests
cargo build --release --locked                      # release binary
docker compose config --quiet                        # validate Compose (needs DISCORD_TOKEN and LAVALINK_PASSWORD)
```

CI runs exactly those steps, plus `cargo fmt --all -- --check`. Clippy is configured with
`correctness` denied and `all`, `complexity`, `perf`, and `style` at warn, so `-D warnings` makes
any warning fatal. Each module keeps its pure logic (query classification, queue arithmetic,
seek parsing, lyric cleaning, volume and control validation) in unit tests.

| Path | Contents |
| --- | --- |
| `src/commands/` | Slash commands and the `/help` registry |
| `src/audio/` | Lavalink client, events, loader, autoplay, idle timer, filters |
| `src/queue/`, `src/playback/` | Queue arithmetic, pagination, shuffle, seek and player ops |
| `src/ui/` | Embeds, now-playing view, and interactive controls |
| `lavalink/application.yml` | Node config: plugins, client order, buffers, remote cipher |
| `docker-compose.yml` | Six-service deployment on an internal bridge network |

Local development runs the node from Compose and the bot directly:

```sh
docker compose up -d lavalink
cargo run
```

Release verification notes live in [`docs/RELEASE.md`](docs/RELEASE.md); per-version rationale is
in [`docs/releases/`](docs/releases).

## License

MIT — see [`LICENSE`](LICENSE).

- Contributing: [`CONTRIBUTING.md`](CONTRIBUTING.md)
- Security policy and private vulnerability reporting: [`SECURITY.md`](SECURITY.md)
- Changelog: [`CHANGELOG.md`](CHANGELOG.md)
