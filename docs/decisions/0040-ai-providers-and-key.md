# 0040: AI providers, "connect with a key", and an encrypted key

Status: accepted. Built: migration 0068, `atlas-ai` (`presets`, `connect`, `secret`), API `GET /ai/providers`, `POST /ai/models`, `POST /ai/test`, Administration > AI assistant.
Amends [0014](0014-ai-integration.md) (the key is no longer "never stored") and builds on [0035](0035-ask-atlas.md) (Ask Atlas is unchanged).

## Context

Setting up AI meant knowing an OpenAI-compatible address, a model id and a server environment variable name, then editing the server's
environment and restarting it. The goal is plug and play: choose a provider, paste a key, see the models, pick one. That needs the key
entered in the browser, so Atlas must keep it. Everything else in 0014 stands: AI is optional, off by default, read-only, and its
output is untrusted.

## Decision

- **Presets with one fixed address each.** `anthropic`, `openai`, `gemini`, `mistral`, `groq`, `openrouter`, `together`. Choosing one stores
  its address server-side; the request cannot supply another, and a preset never gets the private-network allowance. **One legacy exception:** `anthropic`
  existed before presets and still accepts an address and the private-network box on save (people use a proxy), and chat uses what was saved; Connect and Test
  for Anthropic always use the fixed host. A **Custom model**
  (`openai_compatible` or `local`, as before) takes any OpenAI-compatible address, including a model on your own network (Ollama, LM Studio,
  vLLM), under the webhook address rule of [0011](0011-signed-webhooks.md): https and a public address, unless the administrator ticks the
  private-network box. The address is checked again at connection time and the connection goes to exactly the addresses checked.
  A custom endpoint may have no key, and may name one extra header that also carries the key (for services that want `api-key`).
- **Connect.** `POST /ai/models` calls the provider's list endpoint with the typed key (or the saved key, see below). Answers are 200 with
  `ok: false` and a sentence when the provider refuses (a rejected key, no list endpoint, a refused address): a provider's 401 must never be
  mistaken for Atlas's own 401. The administrator can always type a model id by hand. Parsing accepts `{"data": [...]}`, `{"models": [...]}` and a bare
  array. Replies are capped at 4 MiB, 2000 models, ids at 200 characters, no redirects.
- **Private addresses for Connect and Test are an operator decision.** They return provider content to the administrator (model ids, error text, connection
  failures), so on a shared install a tenant administrator's checkbox must not be enough to probe an internal network. A custom endpoint with the
  private-network box only works for Connect and Test when the server sets `ATLAS_AI_ALLOW_PRIVATE=1` (the same pattern as `ATLAS_EMAIL_ALLOW_PRIVATE`, 0039); otherwise
  the page says so and the model id can still be typed. Chat keeps the organisation's checkbox, as before, so existing local-model settings keep working.
- **Test connection.** `POST /ai/test` sends one tiny real chat request (16 output tokens) and reports the answer or the provider's own error
  text, from which any header value Atlas sent is removed. Chat calls during Ask Atlas keep the old rule: provider text is logged, never shown.
- **Key storage: encrypted at rest.** AES-256-GCM through `ring` (already in the build through rustls, so no new crate in `Cargo.lock`; it is now a direct
  dependency of `atlas-ai`). The server secret is `ATLAS_SECRETS_KEY`, 64 hex characters (`openssl rand -hex 32`). The organisation id is the associated data, so
  a sealed key copied into another organisation's row does not open. Format `v1:` + hex(nonce, ciphertext, tag), fresh random nonce each time. **Without the secret
  Atlas refuses to store a key** with a message naming the variable; it never stores plaintext and the running API never generates a secret. `scripts/install.sh` adds one to `deploy/.env` when absent (test: `scripts/tests/install-secrets-key.test.sh`); other installs set it themselves. Changing
  the secret makes stored keys unreadable (shown as such; paste the key again): there is no rotation tool yet.
- **Write-only.** The API returns `api_key_set` and `api_key_source` (`stored`, `stored_unreadable`, `env`, `none`), nothing derived from the key
  (no last-4 hint: it would help guess short keys and is not needed). The request body type prints as `Secret(***)`. A blank key on save keeps the stored one;
  `clear_api_key` (the "Remove key" button) deletes it. Audit rows (`ai.settings_updated`, `ai.models_listed`, `ai.connection_tested`) carry provider, model,
  address, and `key: set | kept | removed | dropped | none`, never the key. The row is written in the same transaction as the change.
- **A stored key is bound to its address.** The stored key is reused by Connect, Test and chat only while provider, address and extra header equal the saved ones. Saving
  with a different address and no new key **drops** the key. Without this rule an administrator could point the stored key at a server they control and read it.
- **Environment variable still works.** `api_key_env` (`ATLAS_AI_KEY_...`) is unchanged and is the fallback when no key is stored; existing settings need no action. A stored key takes precedence.
  A stored key that cannot be decrypted is an error, never a silent fallback to a different key.
- **Permission** is the existing `ai.settings` for every settings, connect and test call. Tenant RLS and the `(tenant_id, updated_by)` foreign key are as in migration 0037.
  Migration 0068 only adds two columns and widens the provider CHECK.
- **Switching on.** A preset needs a key (stored or env) to be switched on; a custom endpoint does not.

## Provider addresses (checked against each provider's documentation, 2026-12-23)

| Preset | Base address | Model list | Source |
|---|---|---|---|
| OpenAI | `https://api.openai.com/v1` | `GET /models`, Bearer | https://developers.openai.com/api/reference/resources/models/methods/list |
| Anthropic | `https://api.anthropic.com` | `GET /v1/models`, `x-api-key`, paged by `after_id` (`has_more`, `last_id`), `limit` up to 1000 | https://platform.claude.com/docs/en/api/models-list |
| Google Gemini | `https://generativelanguage.googleapis.com/v1beta/openai` | `GET /models`, Bearer | https://aistudio.google.com/docs/openai (the OpenAI-compatibility page) |
| Mistral | `https://api.mistral.ai/v1` | `GET /v1/models`, Bearer | https://docs.mistral.ai/api/endpoint/models |
| Groq | `https://api.groq.com/openai/v1` | `GET /models`, Bearer | https://console.groq.com/docs/api-reference#models-list |
| OpenRouter | `https://openrouter.ai/api/v1` | `GET /models/user` (needs a key, so a wrong key is noticed; `/models` is public) | https://openrouter.ai/docs/api-reference/list-available-models |
| Together AI | `https://api.together.ai/v1` | `GET /models` | https://docs.together.ai/docs/openai-api-compatibility |

Unverified or inconsistent in the documentation, so handled defensively and **not tested against the real service**: Mistral's page shows both a `data` wrapper and a bare array;
Together's reference page that I could fetch gave no response shape; Gemini's page does not show the raw list reply, and whether ids come with a `models/` prefix was not confirmed (ids are used exactly as returned);
Anthropic's current example sends `Authorization: Bearer` while Atlas keeps the long-documented `x-api-key` with `anthropic-version: 2023-06-01`, as its chat client already does.
No preset was called with a real key in this work.

## Not done

Key rotation or re-encryption on a new `ATLAS_SECRETS_KEY`; a per-user key; filtering the list to chat-capable models (providers mark this inconsistently, so the list is shown whole and is searchable);
more than 5 pages of Anthropic models; rate limiting of Connect and Test (they need `ai.settings`, are audited, and each is one provider call); encrypting the e-mail password the same way (0039 still stores it as typed;
the vault could be reused); streaming; embeddings. Atlas makes no claim about what a provider does with the data sent to it.

## Addendum: usage and cost

Each provider call writes an `ai.usage` audit row (model, input and output tokens, as the provider reports them; zero when it does not). `GET /ai/usage` (permission `ai.settings`) sums them per day, person and model. Prices per million tokens are optional settings (`numeric`, migration 0069); cost is computed in Postgres `numeric` and shown as an estimate, never as a bill. No new table: the audit log is the append-only record.

## Addendum: usage dashboard and per-model prices

Administration → AI usage and cost (`/ai/usage`) is the dashboard: filters (period, person, model), totals, a daily chart, cost by person and model, a per-model price table and a per-connection table. Prices are per model (`ai_model_prices`, migration 0070, `numeric`); the default price from the AI settings prices any model without its own, and calls with no price at all are counted and left out of the cost, never guessed. Each `ai.usage` row also records the provider and a connection name the admin gives the connection, so a change of key or provider shows as its own line. The key itself, or any hint of it, is never recorded.
