# Total Recall

Search one Telegram supergroup by meaning. The bot embeds incoming messages locally with ONNX Runtime, stores vectors and message metadata in Qdrant, and checks group membership before serving inline results.

## Run with Docker Compose

1. Create a bot with [BotFather](https://t.me/BotFather). Enable inline mode with `/setinline` and set a placeholder such as “Search this group”.
2. Add the bot as an administrator in the target supergroup so it can receive messages and check membership. Give it only the permissions it needs.
3. Copy `.env.example` to `.env` for a new installation. Fill in `TELOXIDE_TOKEN`, `TARGET_CHAT_ID`, `LLM_API_KEY` and `LLM_MODEL_NAME`. Use the full numeric supergroup ID including `-100`. Generate one key and paste the output into `QDRANT_API_KEY` in `.env`.

```sh
openssl rand -hex 32
```

4. Start the services from this directory. The first build downloads Rust dependencies and the CPU runtime. The first launch downloads the model and tokenizer to the cache volume.

```sh
docker compose up --build -d
docker compose logs -f total-recall
```

5. Send `/start` for a copyable search example. Use `/help` for commands and filters or `/terms` for details about Gemini and consent. Send a new message in the group. In a Telegram message field, type your bot's username followed by a space and a search phrase, for example `@your_bot train tickets`. Selecting a result shares an author label and a link in the current chat. For a private search, use the inline query in your conversation with the bot. Tap **Перейти к сообщению** to open the original.

The bot indexes new updates it receives. It cannot backfill earlier history or detect ordinary Telegram message deletions. Edits replace the existing point. Media that lose all searchable text retain their filterable metadata. Edits to commands or unsupported media remove the old point. Posts that were stored before this version are not purged automatically.

The bot registers all five commands in Telegram’s default command menu on startup. It uses MarkdownV2 for command replies and the author label shared from inline search.

## Transcription consent

Everyone starts opted out, including users from earlier versions. Each person controls only their own Telegram user ID, in the target group or in a direct message to the bot.

- `/grant` allows Google Gemini to process media the user posts or edits from then on. In private chats the bot first checks group membership.
- `/revoke` stops new downloads for transcription, cancels pending work and prevents retries. Requests already sent cannot be recalled. Existing descriptions stay searchable. A former group member can still revoke privately.
- The bot ignores consent commands forwarded from other users, sent anonymously or posted in other groups. It uses the sender of a media post, including the person forwarding it. Anonymous posts never go to Gemini.

The payload-only `consents` collection uses the numeric Telegram user ID as point ID and stores `user_id`, `consent_given` and the optional last revocation time `revoked_at`. A later grant does not restart uploads for posts from a revoked grant. At startup the bot scrolls every page into a shared hash map. A grant takes effect after Qdrant confirms the upsert. If a revoke fails, the current process stops transcription for that user and asks them to retry. An unconfirmed change may be lost at restart. Run one bot instance. Changes made directly in Qdrant require a restart to refresh the cache.

## Production

Set `APP_VERSION` in `.env` to a published tag containing these changes and run `docker compose -f docker-compose.prod.yml up -d`. The bot creates missing collections and indexes on startup. Both services use the default Compose network.

The shared key gives the bot full Qdrant access. Keep `.env` private. Traffic is unencrypted. Production publishes no Qdrant ports. The development file publishes 6333 and 6334 on all host interfaces.

## Search

| Inline query | Results |
| --- | --- |
| `@your_bot from:alice type:video кот` | Alice's videos matching кот |
| `@your_bot from:alice` | Alice's messages, newest first |
| `@your_bot type:photo` | Photos, newest first |
| `@your_bot video of a cat` | A text search across all message types |

Only `type:` and `from:` set filters. Put either command anywhere in the query, with no space after the colon. Use a username without the leading @. The bot stores the author's lowercase username at indexing time. Bare mentions and words in any language remain part of the search text.

Supported types are `text`, `photo`, `video`, `video_note`, `document`, `audio` and `gif`. GIF includes both GIF and MPEG-4 animations. A photo sent as a document is a document.

## Storage

The bot stores indexed posts in the Qdrant collection `messages`. Initialization creates it when absent. An existing single-vector collection with this name is incompatible. Use a fresh Qdrant volume or an existing collection with the matching schema. Keep a backup of any old data.

Granite Embedding 97M Multilingual R2 generates 384-dimensional vectors for each message's text, filename and available Gemini fields. Qdrant combines MaxSim and BM25 results with reciprocal rank fusion. The same chat, username and type constraints apply to both searches. Filter-only queries skip embedding.

## Configuration

| Variable | Behavior |
| --- | --- |
| `QDRANT_URL` | Compose uses `http://qdrant:6334`. For a native process, supply a reachable gRPC endpoint. |
| `HF_MODEL_FILE`, `HF_TOKENIZER_FILE` | The example selects the quantized AVX2 model and `tokenizer.json`. Use `onnx/model.onnx` on CPUs without AVX2. |
| `HF_LOCAL_CACHE_DIR` | Keep `cache` for the persistent volume mounted at `/app/cache`. |
| `QDRANT_API_KEY` | Shared by the bot and Qdrant. Compose maps it to `QDRANT__SERVICE__API_KEY` on the server. |
| `LLM_API_KEY`, `LLM_MODEL_NAME` | Both are required. Choose a Gemini model supporting the Interactions API and the media types you use. |

The embedder uses up to four 512-token windows per field with a 32-token overlap. BM25 covers the full extracted text. Docker Compose pins Qdrant 1.20.4 for native BM25 scoring.

## Media and privacy

Without consent, the worker indexes text, captions and available file names. It keeps Telegram file IDs for supported inline previews and skips media downloads. For users who grant consent, the bot sends eligible media to Gemini with the instructions in `data/prompt.md`. Tell group members before enabling this feature. The worker limits downloads to 20 MiB. Audio and video are trimmed to the first 120 seconds. When media processing fails, available text is still indexed.

Qdrant stores text, searchable usernames, generated descriptions, filenames, message links and identifiers. Keep access restricted. Members can invoke inline search in other chats and share links there. A link to a private supergroup still requires access to the original message. Moka caches up to 10,000 profiles with a 24-hour time to live. Authorization is checked separately for every nonempty query.

Filenames remain in previews and BM25 keyword search. New semantic vectors come from captions, message text and the media description. A file with no usable content can have a payload without vectors.

## Daily retry

New writes include an indexed boolean `has_error` and a nullable string `error`. Failures in Telegram download, media preparation, transcription or embedding keep the available content and a diagnostic on the same point. To inspect failures, use this filter in Qdrant and add a `chat_id` condition if the collection contains multiple groups.

```json
{"must": [{"key": "has_error", "match": {"value": true}}]}
```

At 00:00 UTC the running bot scans flagged points in the configured group, one page at a time. It checks each point again before work. Retries of failed downloads and transcriptions require current consent and use the same Gemini retries as initial indexing. Local embedding retries reuse any valid description. Success resets `has_error` to `false` and `error` to `null`. Another failure replaces the diagnostic and leaves the point eligible for a later run. If the bot is offline at midnight, the next run is the following midnight. The worker uses the `Media: ` and `Embedding: ` prefixes to distinguish failures. It skips unrecognized failures without a saved description.

Existing points without these fields still load. The bot cannot distinguish old failures from deliberately skipped uploads and does not backfill them. The live queue holds eight pending jobs in memory. A failed Qdrant write or a process exit before persistence can lose a job. Only persisted failures are available to the daily scan.

## Logging

Set `RUST_LOG` in `.env` and recreate the bot container with `docker compose up -d --force-recreate total-recall`.

```dotenv
RUST_LOG=warn,total_recall=info,teloxide=off
```

For indexing and inference timings, use `warn,total_recall=debug,total_recall::embedding=trace,teloxide=off`. Application events record durations, sizes, result counts, and message IDs. Avoid global trace logging because third-party libraries can include sensitive request data. Docker's local driver rotates bot logs at 10 MB per file and retains three files.

## Local development

The Dockerfile lists the native build dependencies. From the project root, use Rust 1.100.1, a running Qdrant instance and a configured `.env` for a native run. Start the local database with `docker compose up -d qdrant`.

```sh
cargo fmt --check
cargo clippy --locked -- -D warnings
cargo run --locked
```

To run the consent round-trip test, point `QDRANT_TEST_URL` and `QDRANT_TEST_KEY` at a fresh disposable Qdrant instance and run `cargo test --locked -- --include-ignored`. It writes synthetic records and refuses to use an existing `consents` collection.
