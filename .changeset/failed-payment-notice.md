---
"@rustrak/server": minor
"docs": minor
---

Sen3 Plus renewals follow new rules, and Settings > License says where a renewal stands. Three days before it, the page shows the date, or asks for a new card if this one will have expired. When the payment fails it says so at once and Plus stays on for 3 days; still unpaid after that, the subscription is canceled and Plus turns off. A canceled subscription ends with its paid period, without the 7 days Plus used to stay on. A server that cannot reach the license service still keeps Plus for 7 days after its last check, also when the renewal date passes meanwhile. A subscription that ended cannot be restarted, so the page now offers to choose a plan and enter the new key. `GET /api/license` adds `past_due`, `cancels` and `card_expiring`.
