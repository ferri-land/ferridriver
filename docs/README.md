# Maintainer docs

Reference for people working on ferridriver. User-facing documentation
lives at <https://ferri-land.github.io/ferridriver/>
(source: [`site/`](../site/)).

- [`rust-testing.md`](./rust-testing.md) — authoring E2E tests in Rust:
  harness setup, `#[ferritest]` fixture parameters, custom fixtures,
  suites/hooks, action builders, `expect`, and runtime flags.
- [`playwright-compat.md`](./playwright-compat.md) — the compatibility
  harness behind `just compat`: how a spec is run against both runners
  and how a divergence is attributed.
- [`data-tools.md`](./data-tools.md) — how pages are read as Markdown and data:
  why the work is split as it is, what counts as concealed, and the measurements.
- [`backend-quirks.md`](./backend-quirks.md) — undocumented browser,
  protocol and binding behaviour, by backend. Read before changing one.
- [`protocol-deadlines.md`](./protocol-deadlines.md) — how a native
  `page.webmcp` operation's single deadline is shared across backends.
- [`android-device-api.md`](./android-device-api.md) — the `_android`
  device API over an ADB server.
- [`managed-android.md`](./managed-android.md) and
  [`managed-ios.md`](./managed-ios.md) — Android browsers and iOS Safari
  as managed instance targets.
- [`universal-driver.md`](./universal-driver.md) and
  [`universal-driver-inventory.md`](./universal-driver-inventory.md): the
  design under review for driving any browser from a description. Both go when
  it is built, and what is then true moves to the pages above.

Only reference material belongs here. Handover notes, backlogs and design
rationale rot the moment the code moves on; that context belongs in the
commit that made the change, or in the tracker.
