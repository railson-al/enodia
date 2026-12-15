# ADR-009: Icons

Status: accepted by the maintainer · 2026-12-14

- The interface uses Tabler Icons (`@tabler/icons-react`, MIT) instead of Lucide. It has more
  infrastructure icons and is actively maintained. Phosphor Duotone and Hugeicons were compared.
- Only imported icons are bundled. Nothing is loaded from the network.
- Hosts can also show the logo of their system or service, from Simple Icons (`simple-icons`). The
  set is CC0; the Debian logo is CC-BY-SA-3.0, © Software in the Public Interest, Inc. Logos whose
  listed licence is custom, such as Fedora, are left out. Check `license` before adding one.
- The logos are trademarks of their owners. They identify what a host runs and imply no endorsement.
- A logo without a chosen color uses the closest theme color, so it stays readable in both themes.
