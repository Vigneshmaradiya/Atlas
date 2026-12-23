# AI assistant: providers and the key

The AI assistant is optional and off by default. Everything in Atlas works without it. When it is on, the question a person types and the
records the assistant reads to answer it (only what that person may already see) are sent to the provider the organisation chose. Atlas
has no telemetry and does not train on your data. **What a provider does with the data it receives is set by your agreement with that
provider; Atlas makes no claim about it.** Use a model on your own network if the data must not leave it. See ADR 0014 and ADR 0040.

## Set it up (Administration > AI assistant, needs the `ai.settings` permission)

1. **Provider.** Anthropic, OpenAI, Google Gemini, Mistral, Groq, OpenRouter or Together AI (each has one fixed address, shown on the page), or
   **Custom model** for any OpenAI-compatible server, including Ollama, LM Studio or vLLM on your own network.
2. **Key.** Paste the provider's API key and press **Connect**: Atlas asks the provider for its model list. If the key is rejected or the list cannot
   be fetched, the page shows the provider's reason, and you can still type the model id by hand.
3. **Model.** Pick one from the searchable list or type its id, then **Test connection** (one tiny real request; it shows the answer or the provider's error).
4. **Limits**, then switch it on and **Save**.

A custom endpoint must be https on a public address. For a model on your own network tick *Allow a private-network or plain http address*;
only do this where administrators are trusted. The key is optional for a custom endpoint. The model assistant itself then uses that address; but **Connect** and
**Test connection** only reach a private-network or plain http address when the server operator sets `ATLAS_AI_ALLOW_PRIVATE=1` (they show the provider's replies to the
administrator, so this is not left to the organisation's own checkbox). Without it, type the model id by hand. Set it only where administrators are trusted.

## Where the key lives

- A key pasted in the page is **encrypted in the database** (AES-256-GCM) with the server secret **`ATLAS_SECRETS_KEY`**: 64 hex characters, for example
  `openssl rand -hex 32`. Put it in the API's environment (`./scripts/install.sh` generates one into `deploy/.env` when it is absent, for new and existing installs, and never replaces an existing value; the Compose files pass it through).
  **Without it the page refuses to store a key** and says so; nothing is stored in plain text.
- Keep a copy of `ATLAS_SECRETS_KEY` with your other secrets. If it is lost or changed, stored keys cannot be read: the page says so and the key must be pasted again.
  There is no rotation tool yet.
- The key is write-only. The API never returns it (not even its last characters), it is not in the audit log or the logs, an empty key field on save keeps the stored key,
  and **Remove key** deletes it. Anyone who can change the settings can use the stored key only for the provider and address it was saved with; saving a different
  address without entering the key again removes it.
- Operators who prefer to keep keys out of the database can instead set a server environment variable named `ATLAS_AI_KEY_<NAME>` and enter only its name under
  *Advanced*. This is unchanged from earlier versions. A key saved in the page takes precedence.
- Every settings change, model-list request and connection test is in the audit log (who, provider, result), never with the key.

## Good to know

- Provider model lists can include models that cannot chat (embeddings, speech). Atlas shows the list as returned.
- Provider addresses were taken from each provider's documentation (ADR 0040 lists the pages and what was not confirmed). Providers change them;
  if Connect says the address was not found, use **Custom model** with the address from the provider's current documentation.
- `ATLAS_AI_FAKE=1` (tests and development only) replaces the provider with a scripted stand-in. Never set it in production.
