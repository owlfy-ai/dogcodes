# Website brand assets

`app-icon.png` is a direct copy of `apps/desktop/src-tauri/icons/128x128@2x.png`. Use the same white sheepdog on a black tile in the navigation, workflow, download area and footer. CSS rounds the corners without recoloring the icon.

`favicon.svg`, `favicon-32.png` and `apple-touch-icon.png` are the app icon (`apps/desktop/src-tauri/icons/icon-master.png`): the white sheepdog on its black square, so a browser tab shows the same mark as the dock. The SVG and 32px PNG have rounded corners; the touch icon is square because iOS rounds it. They look the same in light and dark browser themes.

The application icon remains in `apps/desktop/src-tauri/icons`. Running `pnpm icons` only regenerates application assets and does not overwrite these website assets.

## Homepage artwork

The landscape follows the desktop welcome screen. The panoramic background was generated with imagegen using `welcome-valley.webp` as a reference. The sheep use the four poses from `apps/desktop/src/assets/welcome-sheep.webp` and the actual marks in `agents/`. Keep the artwork free of product wordmarks and text.

The GitHub READMEs and social cards share `banner.png`. The website loads `flock.webp` (cwebp quality 93) with the PNG as its fallback. The workflow illustrations under `.github/images/readme/` show the cross-device lesson playback demo with playback controls omitted. This is a simulated example with no customer data.
