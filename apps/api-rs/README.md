# Rust data server

Free public GET endpoints, without credentials or an account database. Run `cargo run` with `ENVIRONMENT=dev PORT=8787`. Optional Valkey caching and upstream source configuration are listed in [sample.env](../../sample.env). `/health`, `/docs`, `/openapi.json`, and `/v1/coverage` describe the server. Build the container from this directory. Deployment uses the existing Cloudflare Tunnel to the container host.

The homepage contains MCP setup, CLI commands, the screening guide, and the searchable API reference. `/docs` redirects to `/#api-reference`.

The Rust server also hosts `/privacy-policy`, `/terms-of-service`, and `/support`. Support links to the repository’s GitHub issues.

## IPO endpoints

`GET /v1/ipos?type=mainboard|sme[&page=n]` lists IPOs (id, dates, price band, lot size, issue size, GMP, subscription). Pass an `id` to `/v1/ipo`, `/v1/ipo-gmp`, `/v1/ipo-subscription` or `/v1/ipo-review` for the per-IPO sections. Results are reused from Valkey (or an in-process cache when Valkey is not configured). Listings are cached for 10 minutes, GMP and subscription for 5, detail and review for 30. These endpoints appear in the public "IPO" API reference section in every environment. Dates are ISO 8601 timestamps with explicit timezone offsets; date-only source values use midnight India time (+05:30). Metric comparisons use named keys such as `eps.preIssue` and `eps.postIssue`. Responses omit source URLs, `source`, `statusLabel`, and `fetchedAt`.

### IPO provider

The source is replaceable; the inputs and JSON output are not.

- `src/ipo/model.rs`: the fixed output types. The public JSON is their serialization.
- `src/ipo/provider.rs`: the `IpoProvider` trait (`list`, `detail`, `gmp`, `subscription`, `review`) and a shared HTTP client with retries.
- `src/ipo/ipoji.rs`: the current provider, [IPO Ji](https://www.ipoji.com).
- `src/ipo/mod.rs`: validation and caching for any provider.

To switch, implement `IpoProvider` in a new module, construct it in `src/main.rs`, and point `IPO_SOURCE_BASE_URL` at the new source. Return `None` for anything the source lacks. Give each provider its own `cache_id`, and change it when parsing changes.

IPO Ji publishes no GMP, analyst reviews, news, or anchor investor table, so those fields are null.
