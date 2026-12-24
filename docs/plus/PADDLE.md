# Paddle setup

Paddle Billing sells Plus keys alongside Creem. Keys matching `S3P-` plus 32
base32 characters live in D1; every other key still goes to Creem.

## Pages environment (project `sen3`)

| Name | Value |
|---|---|
| `PADDLE_ENV` | `sandbox` or `production` (API `sandbox-api.paddle.com` / `api.paddle.com`) |
| `PADDLE_API_KEY` | secret; needs `customer_portal_session.write`, `customer.read` (Customers: Read, for the key email) and `subscription.write` (Subscriptions: Write, to cancel after a refund) |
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
npx wrangler d1 execute sen3-plus --remote --file migrations/0002_refunds.sql
npx wrangler d1 execute sen3-plus --remote --file migrations/0004_past_due.sql
```

Run each file once. 0002 only adds columns and a table, so run it before the
code that uses it is deployed. Without it sales, renewals and license checks
still work, but refund events answer 500 and Paddle retries them, and a renewal
is not recorded as the latest payment.

Bind it in the dashboard: Workers & Pages > `sen3` > Settings > Bindings >
Add > D1 database, variable name `PLUS_DB`, then redeploy.

`0004` adds `plus_keys.past_due`, the failed payment notice. Run it before or
after the site deploys: without it everything works except the notice.

## Paddle dashboard

Notification destination URL `https://sen3.penv.cloud/api/paddle/webhook`,
events `transaction.completed`, `subscription.*`, `adjustment.created` and
`adjustment.updated`. Add the adjustment events after migration 0002.

## Refunds

A key is revoked while an approved full refund or chargeback covers its latest
payment. The license check then answers `disabled` and the server turns Plus off
at its next check (at startup, then daily) with no grace. Partial refunds,
credits, chargeback warnings, and refunds of an older payment change nothing.
A chargeback that Paddle wins gives the key back until the end of the paid
period, and so does a later payment. Nothing else does.

The webhook also cancels the subscription at once. If Paddle refuses, the key
stays off and the webhook answers 502 with Paddle's error code (`forbidden`
means `subscription.write` is missing), so Paddle sends the event again: about
two days on live, three attempts on sandbox. After that, replay the
notification through Paddle's API or cancel the subscription in its dashboard.

Test it on a deployment of the site with sandbox values for every Paddle
variable, its own D1 database, and a sandbox notification destination. Point a
test server at it with `SEN3_LICENSE_URL=https://<that site>/api/license`.

1. Buy a plan on `/pricing/` with a Paddle test card. The key shows on the
   thanks page and arrives by email.
2. Paste it in Sen3 under Settings > System > License. Plus turns on.
3. In the sandbox dashboard refund the transaction in full. Sandbox approves
   refunds every ten minutes.
4. The `adjustment.updated` notification shows 200 and the subscription is
   canceled.
5. Restart the Sen3 server to check the license now. Plus is off, with no grace.

## Failed payments

A failed renewal arrives as `past_due` with the billing period already moved to
the unpaid one. The key stays `active` while Paddle retries the card, and the
license answers carry `past_due: true` until the subscription is paid, recovers
or ends. Sen3 shows it on the License page; Plus stays on.

## Endpoints

- `POST /api/paddle/webhook`: signed events; mints, extends or revokes keys. Events for other products' prices on the shared account are ignored.
- `GET /api/paddle/key?txn=txn_...`: `{key, plan}` for a first transaction, else 404.
- `GET /api/paddle/config`: environment, client token and price ids.
