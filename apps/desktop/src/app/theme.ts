export type ThemeChoice = "dark" | "light" | "system";

const query = () => window.matchMedia("(prefers-color-scheme: light)");

export function resolveTheme(choice: ThemeChoice): "dark" | "light" {
  if (choice !== "system") return choice;
  return query().matches ? "light" : "dark";
}

/** Applies a theme and follows the OS while `system` is selected. */
export function applyTheme(choice: ThemeChoice, onChange: () => void = () => {}): () => void {
  const apply = () => {
    document.documentElement.dataset.theme = resolveTheme(choice);
    onChange();
  };
  apply();
  if (choice !== "system") return () => {};
  const media = query();
  media.addEventListener("change", apply);
  return () => media.removeEventListener("change", apply);
}
