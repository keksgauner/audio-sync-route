
## Which file do I need?

| Your system | File ending in |
| --- | --- |
| Windows 10 or 11, Intel or AMD (most PCs) | `_x64-setup.exe` |
| Windows 11 on ARM (Snapdragon) | `_arm64-setup.exe` |
| Debian, Ubuntu, Mint | `_amd64.deb`, on ARM `_arm64.deb` |
| Fedora, openSUSE | `.x86_64.rpm`, on ARM `.aarch64.rpm` |
| Any other Linux | `.AppImage` (`amd64` for Intel or AMD, `aarch64` for ARM) |

- **Windows:** Windows may warn about an unknown publisher, because the installer is not
  signed: choose "More info", then "Run anyway". The player mpv is not included: the app
  fetches it when you press "Download" in the settings under "Programs".
- **Linux, `.deb` and `.rpm`:** mpv is installed with the package.
- **Linux, `.AppImage`:** install the `mpv` package of your distribution first.
- yt-dlp, for pages of video sites, is optional: the same place in the settings fetches it.
- The `.msi` files hold the same as the setup `.exe` and are meant for administrators.
- There are no 32-bit builds.

The interface is in German or English; the language is chosen in the settings.
