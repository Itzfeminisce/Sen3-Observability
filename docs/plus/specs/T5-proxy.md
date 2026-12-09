# T5 license proxy (Cloudflare Pages Function; X's pick pending, build as recommended)
- Lives with the site (T6 folder) under functions/api/license/[action].ts. Read the LATEST Cloudflare Pages Functions docs and Creem license docs (https://docs.creem.io/api-reference/endpoint/activate-license.md, validate-license.md, deactivate-license.md, create-customer-billing.md).
- Env (Pages secrets, set by X): CREEM_API_KEY, CREEM_API_BASE (https://api.creem.io or https://test-api.creem.io), PRODUCT_MONTHLY, PRODUCT_SIX_MONTHLY, PRODUCT_YEARLY.
- Implements CONTRACT.md proxy shape; maps Creem errors to invalid_key / key_in_use (activation limit) / limit. plan from product_id.
- portal: validate key+instance first, then find the customer for that license (read docs: license or subscription lookup) and POST /v1/customers/billing; return {url}.
- Never log keys or bodies. Basic per-IP rate limit if the docs offer a cheap way; else skip. Only POST, JSON, CORS not needed (server-to-server).
- Unit tests for the mapping (vitest or node:test), no network.
