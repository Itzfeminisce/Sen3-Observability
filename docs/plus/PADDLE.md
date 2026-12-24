# Paddle setup

Paddle Billing sells Plus keys alongside Creem. Keys matching `S3P-` plus 32
base32 characters live in D1; every other key still goes to Creem.

## Pages environment (project `sen3`)

| Name | Value |
|---|---|
| `PADDLE_ENV` | `sandbox` or `production` (API `sandbox-api.paddle.com` / `api.paddle.com`) |
| `PADDLE_API_KEY` | secret; needs `customer_portal_session.write` and `customer.read` (Customers: Read, for the key email) |
| `RESEND_API_KEY` | secret; emails the key after checkout. Unset skips the email |
| `RESEND_FROM` | optional sender, default `Sen3 <accounts@penv.cloud>` |
| `PADDLE_WEBHOOK_SECRET` | secret of the notification destination |
| `PADDLE_CLIENT_TOKEN` | public, served by `/api/paddle/config` |
| `PADDLE_PRICE_MONTHLY`, `PADDLE_PRICE_SIX_MONTHLY`, `PADDLE_PRICE_YEARLY` | `pri_...` ids |

## D1

```bash
cd apps/docs
npx wrangler d1 create sen3-plus
npx wrangler d1 execute sen3-plus --remote --file migrations/0001_paddle.sql
npx wrangler d1 execute sen3-plus --remote --file migrations/0004_past_due.sql
```

Bind it in the dashboard: Workers & Pages > `sen3` > Settings > Bindings >
Add > D1 database, variable name `PLUS_DB`, then redeploy.

`0004` adds `plus_keys.past_due`, the failed payment notice. Run it before or
after the site deploys: without it everything works except the notice.

## Paddle dashboard

Notification destination URL `https://sen3.penv.cloud/api/paddle/webhook`,
events `transaction.completed` and `subscription.*`.

## Failed payments

A failed renewal arrives as `past_due` with the billing period already moved to
the unpaid one. The key stays `active` while Paddle retries the card, and the
license answers carry `past_due: true` until the subscription is paid, recovers
or ends. Sen3 shows it on the License page; Plus stays on.

## Endpoints

- `POST /api/paddle/webhook`: signed events; mints or extends keys. Events for other products' prices on the shared account are ignored.
- `GET /api/paddle/key?txn=txn_...`: `{key, plan}` for a first transaction, else 404.
- `GET /api/paddle/config`: environment, client token and price ids.
