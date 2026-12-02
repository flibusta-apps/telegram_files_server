# AGENTS.md

## Project

Rust web server (Axum + teloxide) that acts as a file proxy: uploads files to Telegram chats via bot API, downloads them back on request. Single binary `telegram_files_server`, runs on port 8080.

## Commands

```bash
cargo fmt                  # format (required, lefthook enforced)
cargo clippy               # lint (required, lefthook + CI enforced)
cargo check                # typecheck (required, lefthook enforced)
cargo build --release      # production build
```

Unit tests: `cargo test` (error→HTTP status mapping, redaction, download confinement and chat allow-list, retry and upload timeout behavior).

## Environment

The app reads these env vars at startup (an optional local `.env` is loaded by `dotenvy`; no `.env` file is required or generated):

- `API_KEY` — auth key for API endpoints
- `API_URL` — local Telegram Bot API base URL (`--local` required, cloud `api.telegram.org` is rejected). The Bot API data directory must be shared at the same absolute path with this service.
- `TELEGRAM_CHAT_ID` — target chat for file uploads (i64)
- `TELEGRAM_AUDIO_CHAT_ID` — chat used for uploads with `file_type=audiobook` (i64)
- `TELEGRAM_TEMP_CHAT_ID` — temp chat used for download forwarding (i64)
- `BOT_TOKENS` — JSON array of bot token strings, e.g. `["token1","token2"]`
- `SENTRY_DSN` — Sentry project DSN

Optional access settings:

- `BOT_API_DATA_DIR` — absolute shared Bot API data mount used for downloads (default `/var/lib/telegram-bot-api`). Only regular files under it are served, without traversing symlinks below the mount. Downloads require Linux 5.6+ and seccomp permission for `openat2`.
- `TELEGRAM_DOWNLOAD_ALLOWED_CHAT_IDS` — additional legacy source chats, as comma-separated signed i64 IDs (default: none); downloads always allow `TELEGRAM_CHAT_ID` and `TELEGRAM_AUDIO_CHAT_ID`, and return 403 for other sources.
- `METRICS_API_KEY` — optional non-empty `/metrics` key. Falls back to `API_KEY` only when unset.

Optional numeric limits (must be > 0 if set):

- `UPLOAD_TIMEOUT_SECS` — timeout of the Telegram upload call (default 600, → 504)
- `UPLOAD_PERMIT_TIMEOUT_SECS` — maximum upload concurrency permit wait (default 60, → 503)
- `UPLOAD_BODY_IDLE_TIMEOUT_SECS` — maximum incoming body idle time without non-empty data (default 60, → 408)
- `GET_FILE_TIMEOUT_SECS` — timeout of each Telegram getFile call (default 600, → 504)
- `MAX_UPLOAD_SIZE` — max uploaded file size in bytes (default 2 GiB, → 413)
- `MAX_CONCURRENT_UPLOADS` — concurrent upload limit (default 4)

`RUST_LOG` is an optional log filter (default `info`).

`API_KEY` must be non-empty, `API_URL` a valid URL and `BOT_TOKENS` a non-empty JSON array; otherwise the app refuses to start.

In production, `scripts/start.sh` executes the binary directly using the container environment; secrets are not written to disk. The image runs as UID/GID 101 (the telegram-bot-api user that owns the shared volume). The shared Bot API volume must be readable/traversable by that UID; cleanup also needs write permissions on the documents directories.

## Architecture

- `src/main.rs` — entrypoint: sets up Sentry, tracing, runs web server + cron concurrently via `tokio::join!`
- `src/config.rs` — once-cell lazy config from env vars
- `src/core/bot.rs` — round-robin bot pool across multiple bot tokens
- `src/core/views.rs` — Axum routes + auth middleware; body limit = MAX_UPLOAD_SIZE (+1 MiB)
- `src/core/file_utils.rs` — upload/download logic, forwarded temp messages are deleted by a spawned task ~16s after forward

Key routes: `POST /api/v1/files/upload/`, `GET /api/v1/files/download_by_message/{chat_id}/{message_id}`, `GET /health`, `GET /metrics`

The file routes require `Authorization: Bearer <API_KEY>` or the raw `Authorization: <API_KEY>` form. `/metrics` uses the same header forms with `METRICS_API_KEY` if configured, otherwise `API_KEY`. `/health` is public.

A background cron (`clean_files`) every 5 minutes removes files older than 1 hour from `/var/lib/telegram-bot-api/<bot>/documents/`. This cleanup path is unchanged by `BOT_API_DATA_DIR`.

## CI

- Push to `main`: runs clippy SARIF analysis + builds Docker image → pushes to GHCR + triggers deploy webhook
- PRs to `main`: runs clippy analysis only

## Gotchas

- `cargo clippy` must pass — it runs with `--all-features` in CI
- Lefthook hooks enforce `fmt`, `cargo check`, and `clippy`
- Production Docker image uses `linux/amd64` only
