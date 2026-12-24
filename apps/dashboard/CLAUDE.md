# Sen3 Dashboard (index)

Full text: `archive/CLAUDE-full.md` (next to this file). Never read it whole: run the Read line under a section and read only those lines.

React 19, TanStack Router in file-based mode, Vite, Tailwind and shadcn/ui, `use-intl` for `en`, `zh`, `fr`, `es`, `ro`, `ja` and `ko`. Root context: `/CLAUDE.md`.

## Three layers
A layer imports only from layers strictly below it, never upward. / ```
Read: `sed -n 26,62p archive/CLAUDE-full.md` (lines 26-62)

## The one idea: the browser only ever talks to its own origin
In production that is literally true. `apps/server/src/routes/dashboard.rs` / mounts `dist/` at `/` and keeps the API prefixes (`/api`, `/auth`, `/mcp`,
Read: `sed -n 63,87p archive/CLAUDE-full.md` (lines 63-87)

## Who gets in
Everything behind a session lives under `src/routes/_authenticated/`, a pathless / layout route whose `beforeLoad` is the only guard in the application. Adding a
Read: `sed -n 88,120p archive/CLAUDE-full.md` (lines 88-120)

## Where the data comes from
**TanStack Query owns every read and write; the router decides when they / start.** This is the router's documented composition with Query
Read: `sed -n 121,137p archive/CLAUDE-full.md` (lines 121-137)

### Reads: `queryOptions` factories in `features/<slice>/api/queries.ts`
```ts / export const issueQueries = {
Read: `sed -n 138,163p archive/CLAUDE-full.md` (lines 138-163)

### Loaders start reads and never wait
**A click navigates at once, and the page shows its own skeleton while its / reads are in flight.** A loader that awaits makes the router keep the
Read: `sed -n 164,194p archive/CLAUDE-full.md` (lines 164-194)

### Components decide what the page waits for
- **What the page cannot paint without**: `useSuspenseQuery(options)`. It / picks up the read the loader started; the route's `pendingComponent` is
Read: `sed -n 195,210p archive/CLAUDE-full.md` (lines 195-210)

### Every route that suspends has its own skeleton
`pendingComponent` is the route's own Suspense fallback, mounted in the frame / after the click. Without one the suspension climbs to the boundary above and
Read: `sed -n 211,229p archive/CLAUDE-full.md` (lines 211-229)

### The same route at a new address shows the previous one, dimmed
A filter, a page, a tab, the next event: the route stays, so its skeleton must / not flash on every keystroke. The component reads the address through
Read: `sed -n 230,247p archive/CLAUDE-full.md` (lines 230-247)

### Titles
A page renders its own `<title>`, which React 19 hoists into the document and / keeps current as its data changes. There is no route `head` and no
Read: `sed -n 248,253p archive/CLAUDE-full.md` (lines 248-253)

### Writes: `mutationOptions` factories in `features/<slice>/api/mutations.ts`
```ts / export const issueMutations = {
Read: `sed -n 254,280p archive/CLAUDE-full.md` (lines 254-280)

### What is not a query
The session (`shared/api/session.ts`) stays a store. The router's guard and / `shared/i18n` both need it before a router or a `QueryClient` exists, and
Read: `sed -n 281,286p archive/CLAUDE-full.md` (lines 281-286)

## The URL is the state
`validateSearch` is where a query string becomes typed search, and **whatever it / returns is the canonical URL**. So it never invents a value: `searchPage` answers
Read: `sed -n 287,298p archive/CLAUDE-full.md` (lines 287-298)

## i18n
`shared/i18n/intl.ts` resolves the locale, the timezone and the named formats / **once per reader** and republishes when they change either: the language comes
Read: `sed -n 299,320p archive/CLAUDE-full.md` (lines 299-320)

## On a phone, and installed
The dashboard is an installable PWA and has a phone layout. **The layout / follows the width, never whether it is installed**: below `md` (768 px) it is
Read: `sed -n 321,343p archive/CLAUDE-full.md` (lines 321-343)

## Rules the CI enforces
`src/__tests__/architecture/` holds rule files written on / [archunit](https://github.com/lukasniessen/archunitts). They run in `pnpm test`
Read: `sed -n 344,356p archive/CLAUDE-full.md` (lines 344-356)

## Conventions
- **Navigation is the router's.** `shared/ui/components/link.tsx` and / `shared/ui/hooks/use-router.ts` are `href`-addressed shims over it.
Read: `sed -n 357,373p archive/CLAUDE-full.md` (lines 357-373)

## Where the build ends up
`vite build` writes `dist/`. `scripts/bundle-dashboard.sh` copies it to / `apps/server/static`, which is what `SEN3_DASHBOARD_DIR` defaults to, so
Read: `sed -n 374,383p archive/CLAUDE-full.md` (lines 374-383)
