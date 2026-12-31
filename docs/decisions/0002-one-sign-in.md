# Decision 2: One sign-in for all of Tendwright

- **Status:** accepted
- **Decided by:** Jeremy, 2026-12-30. The details below were chosen while it was built.
- **Issue:** [#157](https://github.com/patchhive/tendwright/issues/157)

## Decision

1. In Tendwright, one key opens every product. A product that runs alone keeps its own key.
2. A page signs in once, on Tendwright's front page, and every product's page is then open in
   that browser.
3. A script or another program keeps using `X-API-Key`. With Tendwright's key, that works for
   every product too.

## How it works

`patchhive_product_core::suite_sign_in` holds all of it. The unified backend turns it on in a
build that contains HiveCore, and nothing else does.

- The browser holds a session cookie, not the key. No script can read it (`HttpOnly`), and
  the browser sends it only to this address (`SameSite=Strict`, path `/api`).
- The server also asks for the header `X-Tendwright-Session` before it looks at the cookie.
  Another site can make a browser send a cookie, but it cannot add a header, because CORS
  allows neither the header nor credentials.
- Sessions live in memory. They end after 12 hours without use, after 7 days, at sign-out, and
  when the server restarts.
- Pages know that they are part of Tendwright because their build sets `VITE_TENDWRIGHT`.

## A product's own key after moving to Tendwright

It keeps working, for that product and no other, so that scripts do not break. It is not a
key to Tendwright's pages. To retire it, remove `<PRODUCT>_API_KEY_HASH` from the settings
file and restart. Once Tendwright has its key, products make no more keys of their own.

Earlier versions saved a copy of Tendwright's key as `HIVE_CORE_API_KEY_HASH`. When you change
Tendwright's key on such an install, remove that line too, or the old key still opens HiveCore.

## What was not chosen

- **The key in `sessionStorage`,** as a product alone does. Any script on the page could read
  it, each new tab would ask again, and all twelve pages would hold a key to everything.
- **Sessions in the database.** They would survive a restart, but a stolen copy of the data
  volume or a restored backup would then matter more, for a person who signs in again in
  seconds.
