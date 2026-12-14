/** Dims the window behind a modal and follows its rounded corners. */
export const OVERLAY = "fixed inset-0 rounded-(--window-radius) bg-overlay";

/** Moving or minimizing the window is not a click away from the dialog. */
export function keepOpenOnTitleBar(event: CustomEvent<{ originalEvent: PointerEvent }>) {
  const target = event.detail.originalEvent.target;
  if (target instanceof Element && target.closest("[data-window-chrome]")) event.preventDefault();
}
