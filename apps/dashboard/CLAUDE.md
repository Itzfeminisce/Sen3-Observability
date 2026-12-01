# Rustrak Dashboard (index)

Full text: `archive/CLAUDE-full.md` (next to this file). Never read it whole: run the Read line under a section and read only those lines.

React 19, TanStack Router in file-based mode, Vite, Tailwind and shadcn/ui, `use-intl` for `en`, `zh`, `fr`, `es`, `ro` and `ja`. Root context: `/CLAUDE.md`.

## Three layers
A layer imports only from layers strictly below it, never upward. / ```
Read: `sed -n 26,62p archive/CLAUDE-full.md` (lines 26-62, 36 lines)

## The one idea: the browser only ever talks to its own origin
In production that is literally true. `apps/server/src/routes/dashboard.rs` / mounts `dist/` at `/` and keeps the API prefixes (`/api`, `/auth`, `/mcp`,
Read: `sed -n 63,90p archive/CLAUDE-full.md` (lines 63-90, 27 lines)

## Who gets in
Everything behind a session lives under `src/routes/_authenticated/`, a pathless / layout route whose `beforeLoad` is the only guard in the application. Adding a
Read: `sed -n 91,123p archive/CLAUDE-full.md` (lines 91-123, 32 lines)

## Where the data comes from
**TanStack Query owns every read and write; the router decides when they / start.** This is the router's documented composition with Query
Read: `sed -n 124,140p archive/CLAUDE-full.md` (lines 124-140, 16 lines)

### Reads: `queryOptions` factories in `features/<slice>/api/queries.ts`
```ts / export const issueQueries = {
Read: `sed -n 141,166p archive/CLAUDE-full.md` (lines 141-166, 25 lines)

### Loaders start reads and never wait
**A click navigates at once, and the page shows its own skeleton while its / reads are in flight.** A loader that awaits makes the router keep the
Read: `sed -n 167,197p archive/CLAUDE-full.md` (lines 167-197, 30 lines)

### Components decide what the page waits for
- **What the page cannot paint without**: `useSuspenseQuery(options)`. It / picks up the read the loader started; the route's `pendingComponent` is
Read: `sed -n 198,213p archive/CLAUDE-full.md` (lines 198-213, 15 lines)

### Every route that suspends has its own skeleton
`pendingComponent` is the route's own Suspense fallback, mounted in the frame / after the click. Without one the suspension climbs to the boundary above and
Read: `sed -n 214,232p archive/CLAUDE-full.md` (lines 214-232, 18 lines)

### The same route at a new address shows the previous one, dimmed
A filter, a page, a tab, the next event: the route stays, so its skeleton must / not flash on every keystroke. The component reads the address through
Read: `sed -n 233,250p archive/CLAUDE-full.md` (lines 233-250, 17 lines)

### Titles
A page renders its own `<title>`, which React 19 hoists into the document and / keeps current as its data changes. There is no route `head` and no
Read: `sed -n 251,256p archive/CLAUDE-full.md` (lines 251-256, 5 lines)

### Writes: `mutationOptions` factories in `features/<slice>/api/mutations.ts`
```ts / export const issueMutations = {
Read: `sed -n 257,283p archive/CLAUDE-full.md` (lines 257-283, 26 lines)

### What is not a query
The session (`shared/api/session.ts`) stays a store. The router's guard and / `shared/i18n` both need it before a router or a `QueryClient` exists, and
Read: `sed -n 284,289p archive/CLAUDE-full.md` (lines 284-289, 5 lines)

## The URL is the state
`validateSearch` is where a query string becomes typed search, and **whatever it / returns is the canonical URL**. So it never invents a value: `searchPage` answers
Read: `sed -n 290,301p archive/CLAUDE-full.md` (lines 290-301, 11 lines)

## i18n
`shared/i18n/intl.ts` resolves the locale, the timezone and the named formats / **once per reader** and republishes when they change either: the language comes
Read: `sed -n 302,319p archive/CLAUDE-full.md` (lines 302-319, 17 lines)

## On a phone, and installed
The dashboard is an installable PWA and has a phone layout. **The layout / follows the width, never whether it is installed**: below `md` (768 px) it is
Read: `sed -n 320,342p archive/CLAUDE-full.md` (lines 320-342, 22 lines)

## Rules the CI enforces
`src/__tests__/architecture/` holds rule files written on / [archunit](https://github.com/lukasniessen/archunitts). They run in `pnpm test`
Read: `sed -n 343,355p archive/CLAUDE-full.md` (lines 343-355, 12 lines)

## Conventions
- **Navigation is the router's.** `shared/ui/components/link.tsx` and / `shared/ui/hooks/use-router.ts` are `href`-addressed shims over it.
Read: `sed -n 356,373p archive/CLAUDE-full.md` (lines 356-373, 17 lines)

## Where the build ends up
`vite build` writes `dist/`. `scripts/bundle-dashboard.sh` copies it to / `apps/server/static`, which is what `RUSTRAK_DASHBOARD_DIR` defaults to, so
Read: `sed -n 374,384p archive/CLAUDE-full.md` (lines 374-384, 10 lines)
