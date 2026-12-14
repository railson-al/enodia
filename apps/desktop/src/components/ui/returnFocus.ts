/** Last focused element of the page itself, ignoring overlays. */
let last: HTMLElement | null = null;

document.addEventListener("focusin", ({ target }) => {
  if (target instanceof HTMLElement && !target.closest('[role="menu"], [role="listbox"], [role="dialog"], [role="alertdialog"]')) {
    last = target;
  }
});

/**
 * For `onCloseAutoFocus`. Radix only returns focus to its own trigger, and
 * most dialogs here open from menus, shortcuts or code.
 */
export function returnFocus(event: Event): void {
  event.preventDefault();
  if (last?.isConnected) last.focus();
}
