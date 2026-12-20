# ADR-010: Design refresh and what it needed from the core

Status: proposed, implemented for review · 2026-12-20

The maintainer supplied a visual mock of the Hosts screen and the host form. The app follows it, and
the screens the mock only names (Terminal, Files, Monitor, Keys, Snippets, Sync, Settings) use the
same parts. The [design system](../../.prd/DESIGN_SYSTEM.md) describes the result.

- The activity bar, sidebar and status bar became one navigation. The terminal keeps its own host
  list, because switching hosts there is the most common step.
- The interface uses Geist and Geist Mono (OFL-1.1), bundled through Fontsource. Terminals keep
  JetBrains Mono. Nothing is loaded from the network.
- The interface stays in English, although the mock is in Portuguese.
- **Environment.** A host is `none`, `staging` or `production`. It syncs like any other field. Records
  from older versions read as `none`; an older version that edits a host drops the field. It is a
  reminder for the user, not an access rule: production only makes every snippet ask before it runs.
- **Connecting without saving.** `user@address` opens a host that Rust keeps in memory, at most 100 of
  them, until the app closes. Fingerprints are checked as for any host. There is no place to save
  its password, so the form does not offer it.
- **Last connection.** Times are stored in the vault of this computer and are not synced: they would
  add a change per connection and tell other devices when each host is used.
- **Test connection.** Signs in with the form as it is, then closes. It never trusts a fingerprint and
  stores nothing. Managed sessions cannot be tested, because the server makes that connection.
