# 0035: Ask Atlas, a read-only analyst over the report engine

Status: accepted for the first slice (ship plan S2). Builds on ADR 0014 (AI integration, stage 0), ADR 0036 (reporting layer, folded in there) and
ADR 0034 (design direction 2). **AI never writes directly and is optional**: every part of this works with AI switched off.

## Decision

1. **Tools are the report engine.** Two read tools join the stage 0 allowlist: `list_datasets` (the datasets the caller may report on, with
   their dimensions, measures and filters) and `run_report` (one report request: dataset, dimensions, measures, filters, sort, limit).
   Both call the same functions as `GET /reports/datasets` and `POST /reports/run`, inside the caller's tenant transaction (RLS) and with the
   caller's permission set, so a dataset the person may not read is refused exactly as on the Reports page. The model never writes SQL: the
   engine only builds statements from its fixed lists. The transaction is dropped, never committed. The model gets at most 50 rows.
2. **Data-source chips.** The composer sends `sources` (`purchasing`, `sales`, `stock`, `finance`); the server maps each to datasets
   (`SOURCES` in `apps/api/src/ai.rs`) and refuses `run_report` outside them. A chip can only narrow what the caller may already read.
3. **The screen re-runs the report.** The answer carries the model's tool calls (the "Reasoning, N steps" list). The chart and table are
   produced by running the last successful `run_report` request again through `/reports/run` as the signed-in person; no model-written
   number is drawn as a chart value. Pin to Home saves that request as an ordinary saved report and pins it.
4. **Without a model.** If AI is off, or the person lacks `ai.use`, the screen says how to enable it and offers rule-based example
   questions: a fixed list of questions, each mapped to a prebuilt example report of the catalogue. They run through `/reports/run` and need
   only `report.read`, so a free self-hosted install has a useful Ask Atlas.
5. **Audit.** `ai.request` now records the question (first 500 characters) next to provider and model; each `ai.tool_call` records the tool,
   whether it succeeded, and its arguments (first 1000 characters). Both use actor kind `ai` with the human's user id, as before. Questions can
   contain anything a person typed, and the audit log is append-only and kept indefinitely (ADR 0002, retention still an open decision). The screen does not
   yet warn people not to put secrets in a question.
6. **Test provider.** `ATLAS_AI_FAKE=1` in the API's environment replaces the provider with a deterministic script (a few keywords become one
   `run_report`, then a fixed sentence). It is an environment variable, not an organisation setting, so an administrator cannot turn it on;
   it exists for the end-to-end tests (`scripts/e2e-isolated.sh` sets it) and local development. Production must not set it.
7. **Surfaces.** A full screen at `/ask` and a side drawer from the top bar on every page share one conversation held in the browser's
   memory; it is dropped when another person signs in and is not stored on the server.

## Not done

Attachments in the composer, conversation history on the server, streaming answers, per-tool and per-role switches (ADR 0014),
a glossary as model context (planned, ship plan S4), and any evaluation of answer quality with a real model: only the test provider
and the Anthropic/OpenAI-compatible request shapes have been exercised by tests.
