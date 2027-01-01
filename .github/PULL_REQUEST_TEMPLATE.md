## Summary

<!-- What changed and why (1–3 bullets). -->

-

## Test plan

- [ ] `pnpm test:unit`
- [ ] `RUST_MIN_STACK=16777216 cargo test -p datazen-rune-host --lib`
- [ ] `cargo test -p datazen --features ai --lib`
- [ ] `node scripts/check-site-seo.mjs`
- [ ] Manual / E2E checks (describe, if applicable):

## Checklist

- [ ] I followed CONTRIBUTING.md
- [ ] No secrets or credentials in the diff
- [ ] Docs / i18n updated if user-facing behavior changed
- [ ] **External contracts**: if this PR touches MCP tools/resources, IPC command shapes, `PROTOCOL_VERSION` / `AI_PROTOCOL_VERSION`, or persisted JSON keys — I read [`docs/development/external-contract-policy.md`](docs/development/external-contract-policy.md), classified breaking vs non-breaking changes, and updated `crates/datazen/src/mcp/fixtures/mcp_external_contract.json` when MCP tool names or input keys changed
