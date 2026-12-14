# ADR-009: Icons

Status: accepted by the maintainer · 2026-12-14

- The interface uses Tabler Icons (`@tabler/icons-react`, MIT) instead of Lucide. It has more
  infrastructure icons and is actively maintained. Phosphor Duotone and Hugeicons were compared.
- Only imported icons are bundled. Nothing is loaded from the network.
