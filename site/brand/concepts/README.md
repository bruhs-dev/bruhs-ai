# Bruhs site concepts

Open [index.html](index.html) directly. Use the top controls to compare the same page in both directions. The review controls sit outside the proposed site. The two designs share the current logo, typeface, desktop capture, and installer requirements.

**Sundown** is the selected direction. Toggle **Show subtitle** on the landing page to compare the headline alone with “Search your notes, meetings, and AI chats”. I’d keep the line because it explains what a visitor can do in the app. Both headings omit the period. GitHub in the header gives access to the repository and license.

The mascot is a single 2D disc. Ordered dithering gives it volume, and the eyes and mouth follow the mouse along its apparent curve. The **Dither** slider starts at 85% and controls the size and contrast of the grain. Stars twinkle, comets cross the sky, the lake shimmers and a breeze moves the pines. Reduced motion freezes the scene, including the gaze.

On Download, the sun sits lower over the lake. The three installers stay one click away, with architecture and file type visible before you choose. The tradeoff is that seeing the actual workspace takes a click on **See the app**.

**Signal** makes the workspace visible immediately. It’s a good alternative if the first question visitors ask is what Bruhs looks like. The platform picker keeps one primary action in view. Switching platforms changes the requirements, file type and button together.

## Research behind the layouts

- [Town's desktop hero on Mobbin](https://mobbin.com/sites/sections/a6486bf8-a881-4bf5-a61b-13dd87b89e95?utm_source=codex&utm_medium=ai-assistant&utm_source_platform=mcp) pairs a short introduction with a prominent app window. [Zed](https://zed.dev/) shows real development work immediately. Signal uses the existing Bruhs workspace capture and lets visitors enlarge it.
- [Notion’s illustrated desktop download on Mobbin](https://mobbin.com/sites/sections/c97a2ca3-d0c7-45c8-8965-524cdd6a6223?utm_source=codex&utm_medium=ai-assistant&utm_source_platform=mcp) uses a drawing to give a utility page personality. Both concepts carry the Bruhs face from the introduction into the download artwork.
- [Linear](https://linear.app/download) separates platforms by name. [Shade’s download section on Mobbin](https://mobbin.com/sites/sections/54f53518-7883-4875-a6a3-b9877c5d2bef?utm_source=codex&utm_medium=ai-assistant&utm_source_platform=mcp) puts architecture next to each option in a compact list. Sundown uses one row per Bruhs package so a visitor can compare all three without switching tabs.
- [Windsurf’s desktop options on Mobbin](https://mobbin.com/sites/sections/7f4d9617-5d2e-40b7-8a66-2002da69e58e?utm_source=codex&utm_medium=ai-assistant&utm_source_platform=mcp) emphasize the selected OS. Signal keeps all three systems visible for people downloading on another computer.

These are visual references. No conversion or usability testing was performed.

## Prototype boundaries

Installer actions show the package filename and link to the live downloads page. Signal starts on macOS as an example. Neither mockup checks a release feed, detects hardware, or starts an installer. In production, retain the site's OS and chip detection, source fallback for Intel Macs, release availability checks and links to release history. These files live outside Astro’s published pages.
