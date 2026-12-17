# provenance-be

Backend hub that stores and syncs ADRs, Specs and Concepts per Project.

## Mock data

Fills the local Docker MongoDB with mock ADRs, Specs and Concepts, so the Mac app's Sync can pull them and hit conflicts against local ADRs.

```sh
docker compose up -d
cargo run --bin seed -- <sign-in-email> [project-identifier]
```

The email is the one you sign in with; it is linked to the Project. The identifier defaults to `example.com/acme/payments`. The command reads `MONGO_URI`, `MONGO_DB`, `GOOGLE_CLIENT_ID` and `ALLOWED_DOMAINS` like the server does, and is safe to run again.

Hub ADRs (all `accepted`, no Rule Checks):

| Hub ADR | Purpose | Local pair |
|---|---|---|
| `Sam_ADR_001` same text but reworded Decisions | Agent can resolve | local unsent `Sam_ADR_001`, wording differs |
| `Sam_ADR_002` Decisions and status differ | unresolved | local unsent `Sam_ADR_002`, status `pending` vs hub `accepted` |
| `Sam_ADR_003` Affects `src/payments/`, Rules "retries use exponential backoff" | unresolved overlap | local unsent `Sam_ADR_020`, Affects `src/payments/`, Rules "retries use fixed delay" |
| `Sam_ADR_004` Affects `src/reports/` | no conflict | none |

Plus 3 Specs (`3fa9c2d1_Spec_001_payment-retries`, `_002_refund-policy`, `_003_monthly-reports`) and 6 Concepts (Payment Retry, Exponential Backoff, Refund, Idempotency Key, Monthly Report, Ledger). Records are authored by `seed@example.com`.

The seed refuses to run unless `MONGO_URI` points at localhost. Pass `--allow-remote` (dev only) to seed a remote database; it overwrites ADRs and Specs that have the same ids.
