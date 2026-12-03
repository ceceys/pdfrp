# Pdfrp: macOS ve Linux'ta kurulum

[English below](#installing-on-macos-and-linux)

Pdfrp 2.0.0'dan beri macOS ve Linux için de yayımlanır. Bütün dosyalar
[Releases](https://github.com/ceceys/pdfrp/releases) sayfasındadır (X.Y.Z sürüm numarasıdır):

| Sistem | Dosya |
|---|---|
| macOS 11 ve üstü, Apple işlemcili Mac (M1 ve sonrası) | `Pdfrp-X.Y.Z-macos-aarch64.dmg` |
| macOS 11 ve üstü, Intel işlemcili Mac | `Pdfrp-X.Y.Z-macos-x86_64.dmg` |
| Linux, 64 bit, her dağıtım | `Pdfrp-X.Y.Z-x86_64.AppImage` |
| Debian, Ubuntu, Linux Mint ve türevleri, 64 bit | `pdfrp_X.Y.Z_amd64.deb` |

Mac'inizin işlemcisini Apple menüsü > Bu Mac Hakkında'da görürsünüz: "Çip: Apple M…" yazıyorsa
`aarch64`, "İşlemci: … Intel …" yazıyorsa `x86_64` dosyasını indirin.

## Dosyayı doğrulama

İsterseniz indirdiğiniz dosyayı aynı sürümdeki `SHA256SUMS.txt` ile doğrulayın. Dosyanın
bulunduğu klasörde:

- macOS: `shasum -a 256 Pdfrp-X.Y.Z-macos-aarch64.dmg`
- Linux: `sha256sum Pdfrp-X.Y.Z-x86_64.AppImage`

Çıkan değer, `SHA256SUMS.txt` içinde o dosyanın satırındaki değerle aynı olmalıdır.

## macOS

1. `.dmg` dosyasını açın; açılan pencerede Pdfrp'yi Uygulamalar (Applications) klasörüne sürükleyin.
2. Pdfrp'yi Uygulamalar klasöründen açın.

**İlk açılış.** Pdfrp, Apple'ın geliştirici imzasını ve noter onayını (notarization) taşımaz.
Bu yüzden macOS ilk açılışta "Pdfrp açılamadı" ya da "Apple, Pdfrp'nin kötü amaçlı yazılım
içermediğini doğrulayamıyor" der. Dosyayı yukarıdaki gibi doğruladıysanız bir kez şöyle izin
verin:

- **macOS 15 (Sequoia) ve sonrası:** Uyarıyı "Bitti" ile kapatın. Sistem Ayarları > Gizlilik ve
  Güvenlik'i açın; aşağıda Pdfrp'nin engellendiğini söyleyen satırın yanındaki "Yine de Aç"
  düğmesine basın, sonra parolanızla onaylayın. Pdfrp'yi yeniden açın ve çıkan pencerede
  "Yine de Aç"ı seçin.
- **macOS 11–14:** Finder'da Uygulamalar klasöründe Pdfrp'ye Control tuşuna basılı tutarak
  tıklayın (ya da sağ tıklayın), "Aç"ı seçin, çıkan pencerede yeniden "Aç"a basın.

Bu izin bir kez verilir; sonraki açılışlarda macOS yeniden sormaz. Pdfrp'yi güncellediğinizde
macOS bir kez daha sorabilir.

**Güncelleme.** Yardım > Güncellemeleri denetle… yeni sürümü bulduğunda "Şimdi güncelle" dosyayı
indirir, SHA-256'sını denetler; Pdfrp kapanınca Finder disk görüntüsünü açar. Pdfrp'yi yine
Uygulamalar klasörüne sürükleyip eskisinin yerine koyun.

## Linux: AppImage

1. Dosyayı çalıştırılabilir yapın: dosyaya sağ tıklayıp Özellikler > İzinler'den "Programın
   çalışmasına izin ver"i seçin ya da uçbirimde `chmod +x Pdfrp-X.Y.Z-x86_64.AppImage` yazın.
2. Dosyaya çift tıklayın ya da uçbirimde `./Pdfrp-X.Y.Z-x86_64.AppImage` yazın.

Kurulum gerekmez; AppImage'ı istediğiniz klasörde tutabilirsiniz. Açılmazsa (FUSE olmayan
sistemlerde) `./Pdfrp-X.Y.Z-x86_64.AppImage --appimage-extract-and-run` ile çalıştırın.

**Güncelleme.** "Şimdi güncelle" yeni AppImage'ı indirir, SHA-256'sını denetler ve Pdfrp kapanınca
eski dosyanın yerine koyup yeni sürümü açar. Dosyanın bulunduğu klasöre yazma izniniz yoksa dosya
yöneticisi indirilen AppImage'ı gösterir; onu eskisinin yerine siz koyarsınız. AppImageUpdate ya da
Gear Lever gibi araçlar da güncellemeyi bulur (AppImage güncelleme bilgisi taşır).

## Linux: Debian ve Ubuntu paketi (.deb)

```sh
sudo apt install ./pdfrp_X.Y.Z_amd64.deb
```

Pdfrp uygulama menüsüne eklenir; uçbirimden `pdfrp` komutuyla da açılır. Kaldırmak için
`sudo apt remove pdfrp`. "Şimdi güncelle" yeni paketi indirir, SHA-256'sını denetler; Pdfrp
kapanınca paket sistemin yazılım yükleyicisinde açılır, kurulumu oradan onaylarsınız.

## İsteğe bağlı programlar

Pdfrp bunlar olmadan da çalışır; aşağıdaki özellikler için bilgisayarda kurulu olmaları gerekir.
Eksik olduğunda Pdfrp ne gerektiğini söyler.

| Özellik | Gereken | Kurulum |
|---|---|---|
| Türkçe metin tanıma (OCR) | Tesseract ve Türkçe dil verisi | Ubuntu/Debian: `sudo apt install tesseract-ocr tesseract-ocr-tur` · Fedora: `sudo dnf install tesseract tesseract-langpack-tur` · macOS (Homebrew): `brew install tesseract tesseract-lang` |
| Word, Excel ve PowerPoint dosyalarından PDF | LibreOffice | [libreoffice.org](https://www.libreoffice.org/) ya da dağıtımınızın paketi |
| e-Belge XML dosyalarından (e-Fatura, e-Arşiv Fatura, e-İrsaliye) PDF | Microsoft Edge, Google Chrome ya da Chromium | [microsoft.com/edge](https://www.microsoft.com/edge) · [google.com/chrome](https://www.google.com/chrome/) · ya da dağıtımınızın `chromium` paketi |

Tesseract'ın Türkçe verisi kuruluysa Pdfrp metin tanımayı Tesseract ile ve Türkçe başlatır. Değilse
Pdfrp'nin yerleşik motoru çalışır; o yalnız İngilizce okur.

## Windows sürümünden farklar

- **Gezgin'deki sağ tık komutları** ("Pdfrp ile PDF'ye dönüştür", "Pdfrp'de birleştir") yalnız
  Windows'tadır. macOS ve Linux'ta dosyaları Pdfrp'de Dosya > Aç ile ya da Birleştir sekmesine
  sürükleyerek açarsınız.
- **Metin tanıma:** Windows'un kendi metin tanıma motoru yerine Tesseract (yukarıda).
- **Office dönüştürme:** Microsoft Office yerine LibreOffice. PDF'yi Word belgesine Pdfrp'nin
  kendi dönüştürücüsü çevirir.
- **Ayarlar ve dil modülleri:** macOS'ta `~/Library/Application Support/Pdfrp`, Linux'ta
  `~/.config` ve `~/.local/share/Pdfrp` altında durur.

---

# Installing on macOS and Linux

Since 2.0.0 Pdfrp is released for macOS and Linux too. Every file is on the
[Releases](https://github.com/ceceys/pdfrp/releases) page (X.Y.Z is the version):

| System | File |
|---|---|
| macOS 11 or later, Apple silicon (M1 and later) | `Pdfrp-X.Y.Z-macos-aarch64.dmg` |
| macOS 11 or later, Intel | `Pdfrp-X.Y.Z-macos-x86_64.dmg` |
| Linux, 64-bit, any distribution | `Pdfrp-X.Y.Z-x86_64.AppImage` |
| Debian, Ubuntu, Linux Mint and derivatives, 64-bit | `pdfrp_X.Y.Z_amd64.deb` |

Apple menu > About This Mac shows your Mac's processor: "Chip: Apple M…" means `aarch64`,
"Processor: … Intel …" means `x86_64`.

**Checking the file.** Compare `shasum -a 256 <file>` (macOS) or `sha256sum <file>` (Linux) with
the file's line in the release's `SHA256SUMS.txt`.

## macOS

Open the `.dmg` and drag Pdfrp into Applications, then open it from there.

**First start.** Pdfrp is not signed with an Apple Developer ID and not notarized, so macOS says
it can't be opened or can't be checked for malicious software. If you have checked the file as
above, allow it once:

- **macOS 15 (Sequoia) and later:** close the warning with Done, open System Settings > Privacy &
  Security, click "Open Anyway" next to "Pdfrp was blocked", confirm with your password, open
  Pdfrp again and choose "Open Anyway".
- **macOS 11–14:** in Finder, Control-click (or right-click) Pdfrp in Applications, choose Open,
  then Open again.

macOS asks only once (and may ask once more after an update). "Update now" downloads the new
disk image, checks its SHA-256 and opens it in Finder as Pdfrp quits; drag Pdfrp into
Applications again to replace the old copy.

## Linux

- **AppImage:** make it executable (`chmod +x Pdfrp-X.Y.Z-x86_64.AppImage`, or Properties >
  Permissions) and run it. No installation needed. Without FUSE, run it with
  `--appimage-extract-and-run`. "Update now" replaces the AppImage with the checked new one and
  starts it; where the folder isn't writable, the file manager shows the download instead.
  AppImageUpdate and Gear Lever find updates too.
- **.deb:** `sudo apt install ./pdfrp_X.Y.Z_amd64.deb`; it adds Pdfrp to the applications menu
  and the `pdfrp` command. "Update now" opens the checked new package in the system's software
  installer.

## Optional programs

| Feature | Needs | Install |
|---|---|---|
| Turkish text recognition (OCR) | Tesseract with its Turkish data | Ubuntu/Debian: `sudo apt install tesseract-ocr tesseract-ocr-tur` · Fedora: `sudo dnf install tesseract tesseract-langpack-tur` · macOS (Homebrew): `brew install tesseract tesseract-lang` |
| Word, Excel and PowerPoint to PDF | LibreOffice | [libreoffice.org](https://www.libreoffice.org/) or your distribution's package |
| e-document XML files (e-invoice, e-archive invoice, e-despatch advice) to PDF | Microsoft Edge, Google Chrome or Chromium | [microsoft.com/edge](https://www.microsoft.com/edge) · [google.com/chrome](https://www.google.com/chrome/) · or your distribution's `chromium` package |

With Tesseract's Turkish data installed, Pdfrp starts text recognition with Tesseract in Turkish;
otherwise its built-in engine reads, in English only.

**Differences from Windows:** File Explorer's right-click commands are Windows only (use File >
Open or drag files onto the Combine tab); text recognition uses Tesseract instead of Windows'
own engine; Office files convert through LibreOffice instead of Microsoft Office, and PDFs to
Word through Pdfrp's own converter.
