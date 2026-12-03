# acadrust 0.6.9: Pdfrp'nin değişiklikleri

Bu klasör [acadrust 0.6.9](https://crates.io/crates/acadrust/0.6.9)'un kaynağıdır (crates.io paketi
`acadrust-0.6.9.crate`, SHA-256
`a0dcab7f550953dff02252a0b941a47918142097d50071311135253f0c5fd84f`; üst kaynak
github.com/hakanaktt/acadrust, işleme `468b9d8e317755209020d5d3f2f1c8a76210c47f`,
`.cargo_vcs_info.json`).

Lisans: Mozilla Public License 2.0 (`LICENSE`, paketteki metin olduğu gibi). Klasördeki her dosya,
değiştirilenler dahil, MPL-2.0 kapsamında kalır. Pdfrp bu kodu `crates/dwg` (migez-dwg) üzerinden
Pdfrp.exe'ye ve migez-cli.exe'ye bağlar (AGENTS.md §1.2, üçüncü MPL-2.0 istisnası; deny.toml).
DWG okuyucu ve yazıcısının bir kısmı ACadSharp'tan (MIT, Albert Domenech) uyarlanmıştır
(`THIRD_PARTY_NOTICES.md`); bu bildirim NOTICE'ta da vardır.

Pdfrp yalnız şu özellikleri açar: `parallel` ve `render`. `render` artık yalnız sahne derleyicisidir:
wgpu çizicisi (`gpu`) ve tek çizgili yedek yazı tipi (`stroke-font`) derlenmez. Yazı tipi MPL-2.0
lisanslı bir varlıktır; derlenmediği için hiçbir PDF'e giremez, yazı tipi bulunamayan metin Pdfrp'de
standart Helvetica ile yazılır.

## Değişen dosyalar

Değişen satırlar `Pdfrp:` diye başlayan bir yorumla işaretlidir. Özgün dosyaların hiçbirinde MPL
başlık yorumu yoktu (lisans paketin `LICENSE` dosyasıyla bildiriliyordu); değişen her dosyanın
başına MPL-2.0'ın Ek A'daki bildirimi ve değişikliğin kısa açıklaması eklendi, böylece dosya tek
başına dolaşsa da lisansı ve değiştirildiği görünür.

### `Cargo.toml`

- **Neden:** Pdfrp'ye wgpu ve tek çizgili yazı tipi girmesin; örnekler, sınamalar ve onların verisi
  bu kopyada yok.
- **Değişiklik:**
  - `render` = earcutr, fontdue, image (yalnız sahne derleyicisi). Yeni `stroke-font` = render
    (yedek yazı tipi). Yeni `gpu` = render, stroke-font, wgpu, pollster (eskiden `render` olan).
    `export`'a `stroke-font` eklendi (davranışı değişmesin).
  - `[[example]]`, `[[test]]`, `[dev-dependencies]` ve `[profile.*]` bölümleri çıkarıldı (dosyaları
    bu kopyada yok; profiller bağımlılıkta yok sayılır).
  - Başa Pdfrp açıklaması eklendi.
- Özgün SHA-256: `e6ae2192d085d48504234a00e81590be725786919d1bdd38726f09b82cca6e7b`
- Değişmiş SHA-256: `86ceee9fdb361263fe81bd25fbe80fa69d40222cbd461859716d8ec80c331dbe`

### `src/render/mod.rs`

- **Neden:** wgpu ve yazı tipi ayrı özelliklere; Pdfrp'nin okuma ve iş sınırları.
- **Değişiklik:**
  - `gpu` ve `ttf_atlas` modülleri ve dışa aktarımları `gpu` özelliğine, `stroke_font` ve
    `acadrust_shp`/`acadrust_shx` `stroke-font` özelliğine bağlandı.
  - `GlyphRun` dışa aktarıldı (sahnedeki metin koşularının türü adlandırılabilsin).
  - `CompileOptions`'a iki alan: `read_files` (varsayılan `true`; `false` ise çizimin adını verdiği
    resim ve altlık dosyaları hiç okunmaz, `is_file` bile çağrılmaz: bir yol ağ paylaşımına
    gidebilir) ve `max_primitives` (varsayılan `None`; sahne bu kadar parçaya ulaşınca çizim durur,
    `Scene` türünde bir atlanan kaydı yazılır).
  - İki yeni işlev dışa açıldı: `draw_order` (bir bloğun varlıklarını `compile`'ın çizdiği sırayla,
    SORTENTS tablosuna göre verir) ve `layout_block_name` (bir düzenin blok kaydının adı). Pdfrp
    bunları çağırır; böylece Pdfrp'nin kendi dosyalarında bu mantığın bir kopyası bulunmaz.
- Özgün SHA-256: `6af8b3dcc655beb502f691823835b5866a70403e6fd8c92992e18484eaaded05`
- Değişmiş SHA-256: `a695e94c1cf0f743442e380d9211c2978f0a485d3f7fc4c78d8c3f2ff7bfa2ab`

### `src/render/scene.rs`

- **Neden:** MTEXT ve ölçü metni satırlara bölünürken parçaların tutamacı (handle) boş kalıyor;
  katmanı kaynaktan bulunamıyor, PDF'te yanlış katmana düşüyordu.
- **Değişiklik:** `GlyphRun`'a `layer` alanı (çözülmüş katman, çizgilerdeki `Style::layer` gibi).
- Özgün SHA-256: `cdcb56272e8c8fc4f90cb51c92fd43533896adeae689cbbb2d7f82d48f059a44`
- Değişmiş SHA-256: `bfb739031f437973b742e5112c5ed895d833fc74b900ea6aac0fc7f1cf15e624`

### `src/render/compile.rs`

- **Değişiklik:**
  - `GlyphRun` kurulurken `layer` doldurulur.
  - `stroke-font` kapalıyken stili bulunamayan metin `FaceFont::Unresolved` olur: tek çizgili yazı
    tipiyle çizgiye çevrilmez, stilin yazı tipi dosyasının adını taşıyan bir `GlyphRun` olarak
    sahneye girer. Bu metin için hiçbir yazı tipi dosyası okunmaz (MTEXT satır yerleşiminde
    ilerleme tahmini kullanılır).
  - `read_files` kapalıyken `read_resource` hiçbir şey okumaz.
  - `max_primitives`: her varlık çizilmeden önce sahnedeki parça sayısı (çizgi, dolgu, metin, resim,
    yedek ve atlanan kayıtları) denetlenir.
  - Blok iç içeliği en çok 64 düzey (`MAX_NESTING`); daha derindeki INSERT "blocks are nested too
    deeply" nedeniyle atlanır. Birbirini çağıran farklı bloklar zinciri döngü değildir ama her düzey
    bir yığın çerçevesidir; yığın taşması yakalanamaz.
  - Karmaşık çizgi tipinin metin ve şekil yerleşimi de `MAX_REPEATS` sınırına uyar.
  - `Compiler::ordered_handles`'ın gövdesi aynı adlı serbest işleve taşındı; yöntem onu çağırır ve
    yeni `draw_order` da onu kullanır (davranış aynı).
- Özgün SHA-256: `f4cf4d5aa21ac64a6bfc2940163d428b0971456f2978acfeea7b4d2e5a01d6e5`
- Değişmiş SHA-256: `c442bb8637bf35bf61a12dbee9c277e08b7d9db45cb026a704c6f68d31924348`

### `src/render/dash.rs`

- **Neden:** Çok kısa desenli bir çizgi tipi uzun bir çizgide milyarlarca kesik üretiyordu
  (bellek sınırsız büyür).
- **Değişiklik:** Desen bir çizgi boyunca 50 000'den çok tekrarlanacaksa (ya da tekrar sayısı sonlu
  değilse) çizgi kesiksiz çizilir (`MAX_REPEATS`).
- Özgün SHA-256: `2227441ef5a33d4c0e3348d13321a1cdcb25204ba742155d27e94d779af958fb`
- Değişmiş SHA-256: `6216994807d377a98544b5eaf57b37415164ded2abb944c6e83efa30c8fdd90c`

### `src/entities/modification/explode/hatch.rs`

- **Neden:** Çok sık aralıklı bir tarama deseni büyük bir sınırda milyarlarca çizgiye bölünüyordu;
  yalnız boşluktan oluşan bir desen hiç parça üretmeden sonsuza yakın dönebiliyordu; konumun
  duyarlılığından kısa bir kesik ilerlemeyi durdurup döngüyü bitmez yapabiliyordu.
- **Değişiklik:** Bir desen ailesi en çok 1 000 000 tarama çizgisi, bir tarama en çok 1 000 000
  parça ve 100 000 000 iş birimi (tarama çizgisi × sınır noktası ve kesik adımı); aşılırsa tarama boş patlar (sahnede yedek kutu olur, Pdfrp onu
  çizmez ve bildirir). İlerlemeyen kesik döngüyü bitirir.
- Özgün SHA-256: `f025941750aadb303f2761de3338dce981c3e5058ed99bc155b7856766fc2b18`
- Değişmiş SHA-256: `30b21a8109c7c77b44958e0ce1b00ef0e9472f2f65ae7b88620a1509a0ba2af9`

### `src/render/ttf_atlas.rs`

- **Değişiklik:** Bir sınama `GlyphRun`'ı yeni `layer` alanıyla kurar (yalnız `gpu` özelliğiyle
  derlenir).
- Özgün SHA-256: `f37bef9ba45eaf5ba9a033e72b30e102144507de56024750ff38214956e3b8b5`
- Değişmiş SHA-256: `43733b7e7c3a0042e7563ec5cc3953ed0dde027f43f143b048b5b6dce41e69b6`

## Çıkarılan dosyalar

crates.io paketindeki şu klasör ve dosyalar bu kopyaya alınmadı; Pdfrp'nin derlemesi, programları ve
sınamaları bunları kullanmaz. Özgünleri crates.io paketinde durur.

- `tests/` (sınamalar ve sınama çizimleri: DWG, DXF, SAT, BIN dosyaları) ve `examples/` (örnek
  programlar ve verileri): Pdfrp deposuna yalnız sentetik ve lisansı kanıtlı sınama verisi girer
  (AGENTS.md §1); bu çizimlerin lisansı ve kaynağı tek tek kanıtlanmadı. Pdfrp'nin sınama çizimleri
  kodda üretilir (`crates/dwg/src/samples.rs`).
- `assets/` (tek çizgili yazı tipinin derlenmiş `acadrust.shx` ve `acadrust.shp` dosyaları): MPL-2.0
  lisanslı bir varlık; Pdfrp'de kullanılmaz.
- `docs/`, `.github/`, `AGENTS.md`, `CONTRIBUTING.md`, `Cargo.lock`, `.gitattributes`,
  `.gitignore`: geliştirme belgeleri ve ayarları.

`src/` içindeki bazı sınama kodları (`#[cfg(test)]`) bu dosyalara başvurur; o sınamalar Pdfrp'de
derlenmez.

## Üst kaynağa bildirim

Yamaları acadrust geliştiricisine önermek (ör. `render`/`gpu` ayrımı, `GlyphRun.layer`, sınırlar)
ağ işidir; karar Pdfrp'nin sahibinindir.

---

# acadrust 0.6.9: Pdfrp's changes (English)

This folder is acadrust 0.6.9's source as published on crates.io (see above). Every file here, the
changed ones included, stays under the Mozilla Public License 2.0 (`LICENSE`). Pdfrp links it into
Pdfrp.exe and migez-cli.exe through `crates/dwg`. None of the original files carried an MPL header;
each changed file now starts with the notice of the MPL's Exhibit A and a line saying what changed,
and its changed lines carry a `Pdfrp:` comment.

- `Cargo.toml`: `render` is the scene compiler alone; `gpu` (the wgpu renderer) and `stroke-font`
  (the single-stroke fallback font, an MPL-2.0 asset) are features of their own, which Pdfrp leaves
  off. The examples, tests, dev-dependencies and profiles are left out.
- `src/render/mod.rs`: those features gate their modules; `GlyphRun` is exported;
  `CompileOptions::read_files` (off: no image or underlay file a drawing names is read) and
  `CompileOptions::max_primitives` (a budget for the scene); `draw_order` (a block's entities in
  the order `compile` draws them, by its sort table) and `layout_block_name` are exported, so Pdfrp
  calls them rather than keeping a copy of that logic in its own files.
- `src/render/scene.rs`: `GlyphRun::layer`, the resolved layer.
- `src/render/compile.rs`: fills `GlyphRun::layer`; without `stroke-font`, text whose font is not
  available becomes a glyph run naming the style's font file; honours `read_files` and
  `max_primitives`; inserts nest at most 64 deep; the body of `Compiler::ordered_handles` is a free
  function the method and `draw_order` share (same behaviour).
- `src/render/dash.rs`: a linetype pattern repeating more than 50 000 times along a polyline is
  drawn continuous.
- `src/entities/modification/explode/hatch.rs`: a pattern of more than 1 000 000 scan lines a
  family, 1 000 000 pieces or 100 000 000 units of work explodes to nothing; a dash too short to
  advance ends its line.
- `src/render/ttf_atlas.rs`: a test builds `GlyphRun` with `layer` (built with `gpu` only).

Left out: `tests/` and `examples/` (their drawings' licences are not established; Pdfrp's test
drawings are made in code), `assets/` (the compiled single-stroke font), `docs/`, `.github/`,
`AGENTS.md`, `CONTRIBUTING.md`, `Cargo.lock`, `.gitattributes`, `.gitignore`. The original files are
in the crates.io package.
