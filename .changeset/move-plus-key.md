---
"@rustrak/server": minor
"docs": minor
---

A Plus key held by a server that is gone can be moved: Settings > License offers "Move it here", which emails a link to the address used at checkout. Confirming it frees the key, and the old server loses Plus at its next check. A key set with `SEN3_LICENSE_KEY` can be moved the same way, and the page now says when a key is in use on another server instead of calling the subscription ended. New endpoints: `POST /api/license/key/move` and `POST /api/license/check`; `GET /api/license` adds `key_in_use`.
