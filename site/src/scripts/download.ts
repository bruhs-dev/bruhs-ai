import { detectChip } from "./chip.js";

const repo = "https://github.com/bryantleft/bruhs-ai";
const source = document.querySelector<HTMLElement>("#source");
if (source?.showPopover) {
  source.popover = "auto";
  const syncSource = () => {
    if (location.hash === "#source") source.showPopover();
    else source.hidePopover();
  };
  window.addEventListener("hashchange", syncSource);
  source.addEventListener("toggle", () => {
    if (!source.matches(":popover-open") && location.hash === "#source") {
      history.replaceState(null, "", location.pathname + location.search);
    }
  });
  syncSource();
}

async function checkMac() {
  if (document.documentElement.dataset.os !== "mac" || (await detectChip()) !== "intel") return;
  document.documentElement.dataset.chip = "intel";
  const note = document.querySelector<HTMLElement>("#intel-note");
  if (note) note.hidden = false;
}

async function loadDownloads() {
  const response = await fetch("/api/latest-release");
  if (!response.ok) return;
  const release = await response.json();
  if (!/^v\d+\.\d+\.\d+$/.test(release.tag_name) || !Array.isArray(release.assets)) return;
  for (const card of document.querySelectorAll<HTMLElement>("[data-package]")) {
    const file = card.dataset.package;
    const link = card.querySelector<HTMLAnchorElement>("[data-package-link]");
    if (!link || !file) continue;
    const asset = release.assets.find((candidate: { name?: string }) => candidate?.name === file);
    if (!asset) {
      link.replaceWith(
        Object.assign(document.createElement("span"), { className: "pending", textContent: "Pending" }),
      );
      continue;
    }
    const name = card.querySelector("h2")?.textContent;
    const size = Number.isFinite(asset.size) ? `, ${(asset.size / 1e6).toFixed(1)} MB` : "";
    link.href = `${repo}/releases/download/${release.tag_name}/${file}`;
    link.title = `${file} (${release.tag_name}${size})`;
    link.setAttribute("aria-label", `Download for ${name}${size}`);
  }
}

// Without release metadata the static links still open the published files.
checkMac().catch(() => {});
loadDownloads().catch(() => {});
