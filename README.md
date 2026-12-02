# CertTally

CertTally helps people with professional certifications keep track of what they need to renew and what they’ve already done. If you keep course records, certificates and receipts in different places, it gives you one place to see your deadlines, continuing education credits and fees.

## What you can do

- Track certifications, renewal dates and past renewal cycles.
- Log courses and other activities, attach evidence, and see which credits are suggested, submitted or accepted.
- Record fees and payments, including shared membership fees.
- Start with built-in templates or enter your own requirements. Check the current rules with your certification provider before submitting credits or renewing.
- Keep records in separate profiles, filter and export reports, and back up or restore a profile with its attachments.

## Screenshots

![CertTally dashboard in light mode showing renewal progress and reminders](docs/screenshots/dashboard.webp)

*Dashboard in light mode.*

![CertTally dashboard in dark mode showing renewal progress and reminders](docs/screenshots/dashboard_dark.webp)

*Dashboard in dark mode.*

![Certifications view showing example credentials and expiration dates](docs/screenshots/certifications.webp)

*Certifications and expiration dates.*

![Activities view showing example courses, workshops and exams](docs/screenshots/activities.webp)

*Learning activities and filters.*

![Reports view showing report filters, exports and evidence checks](docs/screenshots/reports.webp)

*Reports, exports and evidence checks.*

![Settings view showing appearance, reminders and profile tabs](docs/screenshots/settings.webp)

*Appearance and reminder settings.*

## Run CertTally

When a build is published, you’ll find it on [GitHub Releases](https://github.com/h0ek/certtally/releases). If there’s no download for your platform yet, follow the build instructions below.

**Linux (x86_64).** Download the AppImage, make it executable and run it from the download directory:

```sh
chmod +x certtally-1.0.0-alpha.1-linux-x86_64.AppImage
./certtally-1.0.0-alpha.1-linux-x86_64.AppImage
```

If your system doesn’t have FUSE, try `APPIMAGE_EXTRACT_AND_RUN=1 ./certtally-1.0.0-alpha.1-linux-x86_64.AppImage`.

**Windows (x86_64).** Save the portable EXE to a local folder and open it. CertTally requires the Evergreen WebView2 Runtime and the Visual C++ v14 Redistributable for x64. If either is missing, install it from Microsoft. [WebView2](https://developer.microsoft.com/en-us/microsoft-edge/webview2/) · [Visual C++ Redistributable](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist)

The portable EXE has no Authenticode signature. Microsoft Defender SmartScreen may warn about it, and Smart App Control may block it.

## Get started

1. To try the app with sample records, open **Settings → Profiles** and choose **Create demo profile**. You can also start with the empty Personal profile.
2. Add a credential in **Certifications**. For a template, first import one from the bundled pack in **Settings → Templates**.
3. Log a course or another learning activity in **Activities** and attach any supporting files. Open **Dashboard** to see what’s due, or **Reports** to filter and export your records.
4. To keep a backup, open **Settings → Backups** and create a ZIP. Restoring a ZIP creates a new profile.

## Where your data lives

CertTally stores your records in local SQLite databases and copies attachments into each profile’s evidence folder.

- **Linux:** `~/.local/share/certtally/` by default, or `$XDG_DATA_HOME/certtally/` when `XDG_DATA_HOME` is an absolute path. An empty or relative value uses the default.
- **Windows:** `%APPDATA%\certtally\`, even when you run the portable EXE from another folder.

Close any older CertTally instance before opening this build. If the previous `space.outer.certtally` folder contains application data and the new folder is absent, CertTally copies and checks the data before using it. Keep the previous folder until you’ve verified your profiles and attachments. If the previous folder holds application data and the new folder already exists, CertTally stops before opening a profile unless it has already completed a migration. With the app closed, back up both folders, move the unused one aside and try again. Appearance and other interface preferences stay in the existing WebView storage.

You can use your records and the bundled templates offline, without an account. Online catalogue access and update checks are available only in builds with the project’s public signing keys and signed metadata configured. Startup checks are off by default. Backups and exports are unencrypted, so keep them somewhere private.

## Build from source

Install Rust stable, Node.js 22.12 or later, npm and [Tauri’s platform prerequisites](https://v2.tauri.app/start/prerequisites/). Run the commands from the source folder.

**Linux.** Build the AppImage and find it in `target/release/bundle/appimage/`.

```sh
npm ci
npm run tauri build -- --ci --config src-tauri/tauri.appimage.conf.json --bundles appimage -- --locked
```

**Windows.** Install the Visual Studio C++ build tools and WebView2 Runtime listed in Tauri’s prerequisites. Build on native x86_64 Windows. The portable executable is `target\release\certtally.exe`.

```powershell
npm ci
npm run tauri build -- --ci --no-bundle -- --locked
```

## License

CertTally is licensed under the [MIT License](LICENSE). See [third-party notices](THIRD_PARTY_NOTICES.md) for dependency licenses.

## Contributing

Read [CONTRIBUTING.md](CONTRIBUTING.md) to report bugs, suggest improvements, or prepare a change. Propose a certification or activity template with the [catalogue contribution form](https://github.com/h0ek/certtally/issues/new?template=certification_template.yml). Report suspected security vulnerabilities using the process in [SECURITY.md](SECURITY.md).
