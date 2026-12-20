# Total Recall

Search one Telegram supergroup by meaning. The bot embeds incoming messages locally with ONNX Runtime, stores vectors and message metadata in Qdrant, and checks group membership before serving inline results.

## Run with Docker Compose

1. Create a bot with [BotFather](https://t.me/BotFather). Enable inline mode with `/setinline` and set a placeholder such as “Search this group”.
2. Add the bot as an administrator in the target supergroup so it can receive messages and check membership. Give it only the permissions it needs.
3. Copy the example configuration and fill in `TELOXIDE_TOKEN` and `TARGET_CHAT_ID`. Use the full numeric ID, including the `-100` prefix.

```sh
cp .env.example .env
```

4. Start the services from this directory. The first build downloads Rust dependencies and the CPU runtime. The first launch downloads the model and tokenizer to the cache volume.

```sh
docker compose up --build -d
docker compose logs -f total-recall
```

5. Send `/start` to see the usage example and GitHub button. Send a new message in the group. In a Telegram message field, type your bot's username followed by a space and a search phrase, for example `@your_bot train tickets`. Selecting a result shares an author label and a link in the current chat. For a private search, use the inline query in your conversation with the bot. Tap **Go to the message** to open the original.

The bot indexes new updates it receives. It cannot backfill earlier history or detect ordinary Telegram message deletions. Edits replace the existing point. Media that lose all searchable text retain their filterable metadata. Edits to commands or unsupported media remove the old point. Posts that were stored before this version are not purged automatically.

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

The bot always uses the Qdrant collection `messages`. It creates it when absent. An existing single-vector collection with this name is incompatible. Use a fresh Qdrant volume or an existing collection with the matching schema. Keep a backup of any old data.

Granite Embedding 97M Multilingual R2 generates 384-dimensional vectors for each message's text, filename and available Gemini fields. Qdrant combines MaxSim and BM25 results with reciprocal rank fusion. The same chat, username and type constraints apply to both searches. Filter-only queries skip embedding.

## Configuration

| Variable | Behavior |
| --- | --- |
| `QDRANT_URL` | Compose connects to `http://qdrant:6334` without publishing ports. For a native process, supply a reachable gRPC endpoint. |
| `HF_MODEL_FILE`, `HF_TOKENIZER_FILE` | The example selects the quantized AVX2 model and `tokenizer.json`. Use `onnx/model.onnx` on CPUs without AVX2. |
| `HF_LOCAL_CACHE_DIR` | Keep `cache` for the persistent volume mounted at `/app/cache`. |
| `ALLOW_LLM_TRANSCRIPTION` | Defaults to `false`. Set to `true` and rebuild to include FFmpeg. |
| `LLM_API_KEY`, `LLM_MODEL_NAME` | Required only when transcription is enabled. Choose a Gemini model supporting the Interactions API and the media types you use. |

The embedder uses up to four 512-token windows per field with a 32-token overlap. BM25 covers the full extracted text. Docker Compose pins Qdrant 1.20.0 for native BM25 scoring.

## Media and privacy

With transcription disabled, the worker indexes text, captions and available file names. It keeps Telegram file IDs for supported inline previews and skips media downloads. Enabling transcription sends eligible media to Gemini with the instructions in `data/prompt.md`. Tell group members before enabling this feature. The worker limits downloads to 20 MiB and media processing to 90 seconds. Audio and video are trimmed to the first 120 seconds. When media processing fails, available text is still indexed.

Qdrant stores text, searchable usernames, generated descriptions, filenames, message links and identifiers. Keep access restricted. Members can invoke inline search in other chats and share links there. A link to a private supergroup still requires access to the original message. Moka caches up to 10,000 profiles with a 24-hour time to live. Authorization is checked separately for every nonempty query.

The bounded queue holds metadata for eight pending jobs in memory. The worker logs failed writes and continues to the next job without retrying. Unfinished jobs can be lost when the process stops.

## Logging

Set `RUST_LOG` in `.env` and recreate the bot container with `docker compose up -d --force-recreate total-recall`.

```dotenv
RUST_LOG=warn,total_recall=info,teloxide=off
```

For indexing and inference timings, use `warn,total_recall=debug,total_recall::embedding=trace,teloxide=off`. Application events record durations, sizes, result counts, and message IDs. Avoid global trace logging because third-party libraries can include sensitive request data. Docker's local driver rotates bot logs at 10 MB per file and retains three files.

## Local development

The Dockerfile lists the native build dependencies. From the project root, use Rust 1.100.1, a reachable Qdrant instance and a configured `.env` for a native run.

```sh
cargo fmt --check
cargo clippy --locked -- -D warnings
cargo run --locked
```
