# Total Recall

Search one Telegram supergroup by meaning. The bot embeds incoming messages locally with ONNX Runtime, stores vectors and message metadata in Qdrant, and checks group membership before serving inline results.

## Run with Docker Compose

1. Create a bot with [BotFather](https://t.me/BotFather). Enable inline mode with `/setinline` and set a placeholder such as “Search this group”.
2. Add the bot as an administrator in the target supergroup so it can receive messages and check membership. Give it only the permissions it needs.
3. Copy the example configuration and fill in `TELOXIDE_TOKEN` and `TARGET_CHAT_ID`. Use the full numeric ID, including the `-100` prefix. Keep your existing `.env` when upgrading.

```sh
cp .env.example .env
```

4. Start the services from this directory. The first build downloads Rust dependencies and the CPU runtime. The first launch downloads the model and tokenizer to the cache volume.

```sh
docker compose up --build -d
docker compose logs -f total-recall
```

5. Send `/start` to see the usage example and GitHub button. Send a new message in the group. In a Telegram message field, type your bot's username followed by a space and a search phrase, for example `@your_bot train tickets`. Selecting a result shares an author label and a link in the current chat. For a private search, use the inline query in your conversation with the bot. Tap **Go to the message** to open the original.

The bot indexes new updates it receives. It cannot backfill earlier history or detect ordinary Telegram message deletions. Edits replace the existing point. Edits that remove searchable content or turn text into a bot command remove the old point. Posts that were stored before this version are not purged automatically.

## Configuration

| Variable | Behavior |
| --- | --- |
| `QDRANT_URL` | Compose connects to `http://qdrant:6334` without publishing ports. For a native process, supply a reachable gRPC endpoint. |
| `QDRANT_COLLECTION` | Keep your existing name to reuse a compatible collection. The default example uses `telegram_messages`. |
| `HF_MODEL_OWNER`, `HF_MODEL_NAME` | The example uses [Granite Embedding 97M multilingual r2](https://huggingface.co/ibm-granite/granite-embedding-97m-multilingual-r2). |
| `HF_MODEL_FILE`, `HF_TOKENIZER_FILE` | The example selects the quantized AVX2 model and `tokenizer.json`. Use `onnx/model.onnx` on CPUs without AVX2. |
| `HF_LOCAL_CACHE_DIR` | Keep `cache` for the persistent volume mounted at `/app/cache`. |
| `ALLOW_LLM_TRANSCRIPTION` | Defaults to `false`. Set to `true` and rebuild to include FFmpeg. |
| `LLM_API_KEY`, `LLM_MODEL_NAME` | Required only when transcription is enabled. Choose a Gemini model supporting the Interactions API and the media types you use. |

The tokenizer truncates inputs to 512 tokens. The storage format expects 384-dimensional cosine vectors. The embedder accepts pooled output or applies CLS pooling to token-level output. Use a fresh collection when changing to a different embedding model. Back up existing Qdrant volumes before changing server versions. Compose pins Qdrant v1.20.0. If your existing volume uses a newer release, preserve that version to avoid a downgrade.

## Media and privacy

With transcription disabled, the worker indexes text, captions and available file names. It keeps Telegram file IDs for supported inline previews and skips media downloads. Enabling transcription sends eligible media to Gemini with the instructions in `data/prompt.md`. Tell group members before enabling this feature. The worker limits downloads to 20 MiB and media processing to 90 seconds. Audio and video are trimmed to the first 120 seconds. When media processing fails, available text is still indexed.

Qdrant stores text, generated descriptions, message links and identifiers. Keep access restricted. Members can invoke inline search in other chats and share links there. A link to a private supergroup still requires access to the original message. Moka caches up to 10,000 profiles with a 24-hour time to live. Authorization is checked separately for every nonempty query.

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
cargo run --locked
```
