# Paddle setup

Paddle Billing sells Plus keys alongside Creem. Keys matching `S3P-` plus 32
base32 characters live in D1; every other key still goes to Creem.

## Pages environment (project `sen3`)

| Name | Value |
|---|---|
| `PADDLE_ENV` | `sandbox` or `production` (API `sandbox-api.paddle.com` / `api.paddle.com`) |
| `PADDLE_API_KEY` | secret; needs `customer_portal_session.write`, `customer.read` (Customers: Read, for the key email), `subscription.write` (Subscriptions: Write, to cancel after a refund or an unpaid renewal; it includes reading them) and `transaction.read` (Transactions: Read, to see that the card expires before the renewal) |
| `RESEND_API_KEY` | secret; emails the key after checkout and the link that moves one. Unset skips the first and refuses the second |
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
npx wrangler d1 execute sen3-plus --remote --file migrations/0003_moves.sql
npx wrangler d1 execute sen3-plus --remote --file migrations/0004_renewals.sql
```

Run each file once. 0002 only adds columns and a table, so run it before the
code that uses it is deployed. Without it sales, renewals and license checks
still work, but refund events answer 500 and Paddle retries them, and a renewal
is not recorded as the latest payment.

`0003_moves.sql` only adds the `plus_moves` table and does not need `0002`.
Until it is run, moving a key answers `503`; nothing else reads the table.

`0004_renewals.sql` only adds columns, so run it before the site deploys too.
Without it sales, renewals and license checks still work, but no failed payment
or cancellation is known: nobody is told, and an unpaid key stays on until
Paddle ends the subscription.

Bind it in the dashboard: Workers & Pages > `sen3` > Settings > Bindings >
Add > D1 database, variable name `PLUS_DB`, then redeploy.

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

Test it on the test copy, https://sandbox.sen3.pages.dev. Actions > Deploy Site >
Run workflow with **sandbox** ticked deploys the chosen branch there. It runs on
the Pages preview settings: sandbox values for every Paddle variable and its own
D1 database, `sen3-plus-sandbox`, which needs each migration too. In Paddle's
sandbox dashboard the notification destination is
`https://sandbox.sen3.pages.dev/api/paddle/webhook`, with the events and API key
permissions listed above. Point a test server at it with
`SEN3_LICENSE_URL=https://sandbox.sen3.pages.dev/api/license`.

1. Buy a plan on `/pricing/` with a Paddle test card. The key shows on the
   thanks page and arrives by email.
2. Paste it in Sen3 under Settings > System > License. Plus turns on.
3. In the sandbox dashboard refund the transaction in full. Sandbox approves
   refunds every ten minutes.
4. The `adjustment.updated` notification shows 200 and the subscription is
   canceled.
5. Restart the Sen3 server to check the license now. Plus is off, with no grace.

## Renewals

| When | Plus | License page |
|---|---|---|
| 3 days before the renewal | on | Renews on [date], or Update your card if it will have expired by then |
| The payment fails | on | Payment failed |
| 3 days after it failed, unpaid | off | Subscription ended |
| The customer canceled | on until the paid period ends, then off | Ends [date], then Subscription ended |
| The server cannot reach this site | on for 7 days after its last answer | Couldn't check your key |

- **The site counts the 3 days**, from the `occurred_at` of the first `past_due`
  event (`plus_keys.past_due_since`). It does not use Paddle's payment recovery
  setting, which runs for up to 30 days and is shared with the account's other
  product. Do not shorten it for Sen3.
- **It acts when it is asked.** There is no cron: once the 3 days are over, the
  next license check or subscription event reads the subscription from Paddle.
  If that says it was paid, the key stays on. If it is still `past_due`, the
  subscription is canceled. The key is off either way when Paddle cannot be read
  or refuses to cancel, and both are tried again at the next check or event.
- **If no server ever checks** and no event comes, nothing here cancels. Paddle
  retries the card for up to 30 days, then does what the account's recovery
  setting says: cancel, unless somebody changed it.
- **A late event costs nothing.** A renewal without news keeps the key on for 3
  days past its date. Then Paddle is asked before the key ends.
- **The card** is the one of the subscription's latest completed payment, read
  within 3 days of the renewal and not stored. Without `transaction.read`, or for
  a payment that was not by card, the page just says when it renews.
- **A canceled subscription cannot be restarted** (Paddle has no way to). Paying
  again is a new checkout, which gives a new key to enter in the server.

Sen3 servers from before these rules keep Plus for 7 days after `expired`, and
show none of the notices. They follow the rules once updated.

## Endpoints

- `POST /api/paddle/webhook`: signed events; mints, extends or revokes keys. Events for other products' prices on the shared account are ignored.
- `GET /api/paddle/key?txn=txn_...`: `{key, plan}` for a first transaction, else 404.
- `GET /api/paddle/config`: environment, client token and price ids.
- `POST /api/license/move` `{key}`: called by a Sen3 server for a key another install holds. Emails the checkout address a link and answers `{status: "sent"}`, or `{status: "free"}` when no install holds the key. `429 wait` with `retry_after` within 10 minutes of the last email or after 5 in a day, `422 not_movable` for a Creem key, `503`/`502 unavailable` when the email cannot be sent.
- `POST /api/license/move/confirm` `{token}`: called by the button on `/move-key/`. Frees the key, once. `410 link_expired` when the link is used, older than an hour, or was asked for when another install held the key; `409 subscription_ended` when there is nothing left to move.

## Moving a key off a lost server

A key is bound to one install. When that install is gone, Settings > License on
the new server offers **Move it here**; the buyer confirms from their inbox and
the owner presses Activate.

- The link's token sits in the URL fragment and only its SHA-256 is stored, with
  the instance that held the key. Opening the page sends nothing: the button does.
- The old server, if it still runs, gets `inactive` while nobody holds the key
  and keeps Plus for 3 days (7 before the rules above), so a mistaken confirm
  costs nothing: the owner presses **Move it here** on it again.
  Once the new server activates, it gets `key_in_use` and loses Plus at its next
  daily check. It never takes the key back by itself.
- Asking about a key whose subscription ended also answers `sent`; the email says
  it has ended and carries no link.

### Creem keys

Creem frees an instance only by its id (`POST /v1/licenses/deactivate` needs
`key` and `instance_id`), and the proxy keeps neither ids nor addresses for
them, so those keys go to support. To free one by hand, with the store's key:
`POST /v1/licenses/validate` with the key alone gives the license `id`,
`GET /v1/licenses/{id}/instances` lists its instances, and `deactivate` takes the
active one's id.
