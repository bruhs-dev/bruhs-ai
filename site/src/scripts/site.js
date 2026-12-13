const movedSections = new Map([
  ["#source", "/download#source"],
  ["#get", "/download"],
]);
const movedSection = movedSections.get(location.hash);
if (movedSection) location.replace(movedSection);

// "Send to desktop" (phones and tablets, see public/os.js): the share sheet
// hands the link to AirDrop, Messages or Mail; without one, copy it.
for (const button of document.querySelectorAll("button[data-share]")) {
  if (!(button instanceof HTMLButtonElement)) continue;
  const label = button.querySelector("[data-label]");
  const text = label?.textContent ?? "";
  const status = button.parentElement?.querySelector("[data-share-status]");
  const fallback = button.parentElement?.querySelector("[data-share-url]");
  let reset = 0;
  button.addEventListener("click", async () => {
    if (button.getAttribute("aria-disabled") === "true") return;
    const link = { title: "bruhs", text: "bruhs, your local-first digital brain. Download it on your desktop.", url: "https://bruhs.ai/download" };
    clearTimeout(reset);
    if (label) label.textContent = text;
    if (status) status.textContent = "";
    button.setAttribute("aria-disabled", "true");
    try {
      if (navigator.share) {
        try {
          await navigator.share(link);
          return;
        } catch (error) {
          if (error instanceof DOMException && error.name === "AbortError") return;
        }
      }
      try {
        await navigator.clipboard.writeText(link.url);
        if (label) label.textContent = "Link copied";
        if (status) status.textContent = "Link copied. Open it on your desktop.";
      } catch {
        if (fallback instanceof HTMLInputElement) {
          fallback.hidden = false;
          if (document.activeElement === button || document.activeElement === document.body) {
            fallback.focus();
            fallback.select();
          }
        }
        if (status) status.textContent = "Select and copy the link to open it on your desktop.";
      }
    } finally {
      button.removeAttribute("aria-disabled");
    }
    reset = window.setTimeout(() => {
      if (label) label.textContent = text;
    }, 1600);
  });
}
