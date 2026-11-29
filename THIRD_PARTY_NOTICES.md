# Third-party notices

CertTally’s source is licensed under [MIT](LICENSE). Dependencies keep their upstream licenses.

- [Dependency license inventory](licenses/LOCKFILE-LICENSES.txt) covers both lockfiles, including optional, test and build dependencies.
- [Frontend notices](licenses/FRONTEND-NOTICES.txt) preserves the upstream license texts and attributions, including Lucide and its Feather-derived icons, Svelte and the Tauri packages.
- SQLite’s bundled C code is in the [public domain](https://www.sqlite.org/copyright.html). The Rust bindings have separate licenses listed in the inventory.

## Redistributing binaries

Review the exact AppImage and EXE before distributing them. An AppImage may include shared libraries and helpers such as GTK3, GLib and WebKitGTK. Provide the copyright notices, license texts, corresponding source and relinking materials required by each included component. See the [release procedure](release/MAINTAINERS.md) for the artifact review. [GTK3 documentation](https://gnome.pages.gitlab.gnome.org/gtk/gtk3/) · [WebKitGTK documentation](https://webkitgtk.org/reference/webkit2gtk/stable/)
