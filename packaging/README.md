# packaging

Pdfrp'nin Windows sürümü `kurulum\pdfrp.iss` ile derlenir. 1.3.0'dan beri macOS ve Linux
sürümleri buradaki betiklerle derlenir; ikisini de `.github/workflows/release.yml` çalıştırır:

- `linux/package.sh`: AppImage (`Pdfrp-X.Y.Z-x86_64.AppImage`) ve Debian paketi
  (`pdfrp_X.Y.Z_amd64.deb`). Masaüstü dosyası, MIME türleri (PDF, UDF, e-Fatura XML) ve AppStream
  bilgisi `linux/io.github.ceceys.Pdfrp.*` dosyalarındadır.
- `macos/package.sh`: işlemci başına bir disk görüntüsü (`Pdfrp-X.Y.Z-macos-aarch64.dmg`,
  `Pdfrp-X.Y.Z-macos-x86_64.dmg`). Belge türleri (PDF, UDF, XML) `macos/Info.plist.in`'dedir.
  Apple Developer kimliği yoksa uygulama yalnız ad-hoc imzalanır, noter onayı (notarization) almaz.
- `env.sh`: ortak işler (lisans dosyaları, simgeler, OCR modelleri, çeviri yardımcısı).
- `icons.sh`: logo değişirse `assets/pdfrp/simge-<boyut>.png` dosyalarını yeniden çizer.

Kullanıcıya yönelik kurulum notları: `docs/mac-linux-kurulum.md`. `freebsd/`, `web/`,
`windows/` ve Flatpak dosyaları üst kaynaktan gelir ve bakımda değildir.

Pdfrp's Windows release is built with `kurulum\pdfrp.iss`. Since 1.3.0 the macOS and Linux
releases are built with the scripts here (`linux/package.sh`, `macos/package.sh`), both run by
`.github/workflows/release.yml`. The FreeBSD, web, Windows (WiX) and Flatpak files come from the
upstream project and are not maintained.
