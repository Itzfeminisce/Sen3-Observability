---
"@rustrak/server": minor
---

OTLP spans with an error status or an `exception` event now also create an error event, so failures sent over OpenTelemetry show up as issues linked to their trace.
