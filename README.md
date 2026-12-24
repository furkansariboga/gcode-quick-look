<img src="docs/icon.png" width="128" alt="">

# G-code Quick Look

Select a G-code file in Finder, press Space, and see its tool path in 3D. Zoom,
move and rotate it with a mouse or a trackpad, and go through it layer by layer.
For 3D printing and CNC. Free and open source.

![A 3D print at layer 75 of 100, and the tool path of a milled plate](docs/preview.png)

[Türkçe](#türkçe)

## What it shows

**3D printing** (the G-code of common printer firmware):

- Printed lines in the color of their feature, such as outer wall or infill, when
  the slicer writes it in comments. Common 3D printing slicers do. Other files are
  colored by height.
- A slider for the layers, and travel moves if you want to see them
- Size, layers and filament length, and the printing time when the file states it
- Arcs, absolute and relative extrusion, and binary G-code (`.bgcode`)

**CNC** (the G-code of common CNC controls):

- Cuts, colored by depth, drilled holes and rapid moves
- Arcs and helices in all three planes, with I/J/K or R; `G90.1`; inches and millimeters
- Drilling cycles `G73`, `G74`, `G76` and `G81` to `G89`, with `G98` and `G99`
- A slider that goes through the program

Finder also gets thumbnails.

## Install

Needs macOS 10.15 or later. One app runs on both Intel and Apple Silicon Macs.

### With Homebrew

```bash
brew install --cask furkansariboga/tap/gcode-quick-look
```

```bash
open "/Applications/G-code Quick Look.app"
```

Open the app once, as above. This tells macOS about the Quick Look extension.
Homebrew does not run on macOS 10.15. There, use the zip.

The app is not notarized. The [cask](https://github.com/furkansariboga/homebrew-tap)
removes the quarantine mark of the download from this app, so Gatekeeper does
not check it. If you do not want this, use the zip.

To update:

```bash
brew upgrade --cask gcode-quick-look
```

After an upgrade, open the app once. Until then the preview may not work.

To uninstall:

```bash
brew uninstall --cask gcode-quick-look
```

### With the zip

1. Download `GCodeQuickLook-….zip` from the [releases](../../releases) and open it.
2. Move **G-code Quick Look** to your Applications folder.
3. Open the app once. This tells macOS about the Quick Look extension.
4. Select a G-code file in Finder and press Space.

The app is not notarized, because that needs a paid Apple account. If macOS
refuses to open it, choose **Open Anyway** in System Settings > Privacy &
Security, or run this in Terminal:

```bash
xattr -dr com.apple.quarantine "/Applications/G-code Quick Look.app"
```

## Controls

| | Trackpad | Mouse |
| --- | --- | --- |
| Rotate | Click and drag | Drag |
| Move | Two fingers | Right-drag, middle-drag or Shift-drag |
| Zoom | Pinch, or Option + two fingers | Wheel, or Option-drag |
| Turn the picture | Twist with two fingers | |
| Show everything | Double-click, or double-tap with two fingers | Double-click |
| Layers | The slider on the right | The slider on the right |

The bar at the bottom changes what dragging does, has standard views, and shows
or hides travel moves.

## File types

macOS gives a file to Quick Look by its extension. Many extensions are used for
G-code, and some of them for other files too.

| Used by this app | |
| --- | --- |
| `.gcode` `.gco` `.g` `.gc` | 3D printers, and some CNC software |
| `.bgcode` | Binary G-code |
| `.nc` `.cnc` `.ngc` `.tap` `.mpf` `.eia` `.ptp` | CNC |

macOS itself has no preview for any of these. Some also belong to other files:
`.nc` to NetCDF data, `.g` to mathematics and CAD software, `.tap` to test reports and tape
images. The app looks at the content. If it is not G-code, the preview says so,
and thumbnails keep the plain icon. If you have another preview for such files,
macOS decides which one it uses.

Not used, although some G-code has these extensions:

- `.txt`, `.h`, `.iso`, `.min`, `.din`: mostly other files, and macOS already knows
  the first three
- `.spf`: subprograms of some controls, which are no complete path; also a type of font
- `.nci`: an intermediate format of CAM software, not G-code
- `.3mf`: sliced projects. [CAD Quick Look](https://github.com/furkansariboga/cad-quick-look) shows the model in them.

## What it does not show

The preview reads the program; it does not simulate a machine. When something is
missing from the picture, an orange note at the top says what.

- Variables, macros, subprograms, loops and conditions (`#1`, `G65`, `M98`, `IF`,
  `WHILE`) are not run. Moves whose position is unknown because of them are not drawn.
- Rotated, scaled and polar coordinates (`G68`, `G51`, `G16`), rotary axes, splines
  and lathe commands are not supported.
- Cutter compensation is not applied, and all work offsets are at the same zero.
- Drilling cycles are one line for each hole, without the pecks.
- A program starts at zero when it does not say where. The first rapid move, and
  the first one after homing a CNC machine, are not drawn.
- Very large files are simplified, and the note says how much. In files with
  millions of moves, infill can be left out. The size stays exact.
- The width of CNC paths is only for the eye. It is not the width of the tool.

Do not use the preview to decide whether a program is safe to run.

## If the preview does not appear

- Open the app. It says whether the extension is active.
- See which type macOS uses for the file:

  ```bash
  mdls -name kMDItemContentType part.nc
  ```

  If the answer does not start with `io.github.furkansariboga`, another app gives
  the file its own type. Please open an issue that names it.
- Restart Quick Look:

  ```bash
  qlmanage -r
  ```

## Privacy and safety

The app does not use the network and changes no settings. The extensions run in
the macOS sandbox and can only read the file that is shown. The reader is
written in Rust, with unsafe code only at the border to C. Memory, time and the
number of points have limits, and the tests read many damaged files.

## Build

Needs Xcode, CMake, Python 3 and Rust (with `rustup`).

```bash
rustup target add aarch64-apple-darwin x86_64-apple-darwin
```

```bash
scripts/build.sh
```

This builds, runs the tests, and writes the app and the zip to `dist/`. The tests
of the reader run with `cargo test` in `core/`. `scripts/install.sh` installs the
app for your user account. `scripts/uninstall.sh` removes it.

| Folder | What it holds |
| --- | --- |
| `core/` | G-code reader, camera and thumbnail drawing, in Rust |
| `mac/` | App, preview extension and thumbnail extension, in Objective-C++ |
| `packaging/icon/` | The app icon; `scripts/make-icon.sh` makes it |
| `tests/` | Tests of the app, and the sample files |

`tests/verify_quicklook.py` checks the installed extension inside the system's
Quick Look. It needs a build with `-DGQL_DIAGNOSTICS=ON`: then it checks that the
picture stays still. With `-DGQL_SELF_TEST=ON` too, that build moves the view by
itself, to check zoom, move, rotate and the slider.

macOS 10.15 is the build target, but no test has run on a 10.15 machine yet.
Reports are welcome.

## Contact

Report problems in the [issues](../../issues), or write to furkansaribogaci@gmail.com.

## License

[MIT](LICENSE). The app includes some Rust libraries; see
[third_party/NOTICES.md](third_party/NOTICES.md). The same texts are in the app,
in `Contents/Resources/Licenses`. Product names only say which files the app can
read. This project has no connection to their owners.

## Türkçe

Finder'da bir G-code dosyası seçin ve boşluk tuşuna basın: takım yolu 3D olarak
açılır. Fare veya trackpad ile yakınlaştırabilir, taşıyabilir, döndürebilir ve
katman katman gezebilirsiniz. 3D baskı ve CNC içindir. Ücretsiz ve açık kaynaktır.

**Kurulum** (macOS 10.15 ve sonrası, Intel ve Apple Silicon için tek uygulama):

Homebrew ile:

```bash
brew install --cask furkansariboga/tap/gcode-quick-look
```

```bash
open "/Applications/G-code Quick Look.app"
```

Uygulamayı yukarıdaki gibi bir kez açın. macOS, Quick Look eklentisini böyle bulur.
Homebrew macOS 10.15'te çalışmaz, orada zip dosyasını kullanın.

Uygulama Apple tarafından onaylanmış (notarized) değildir.
[Cask](https://github.com/furkansariboga/homebrew-tap), indirme sırasında konan
karantina işaretini bu uygulamadan kaldırır, bu yüzden Gatekeeper onu denetlemez.
Bunu istemiyorsanız zip dosyasını kullanın.

- Güncelleme: `brew upgrade --cask gcode-quick-look`. Güncellemeden sonra uygulamayı
  bir kez açın, yoksa önizleme çalışmayabilir.
- Kaldırma: `brew uninstall --cask gcode-quick-look`

Zip ile:

1. [Sürümler](../../releases) sayfasından zip dosyasını indirip açın.
2. **G-code Quick Look** uygulamasını Uygulamalar klasörüne taşıyın.
3. Uygulamayı bir kez açın. macOS izin vermezse Sistem Ayarları > Gizlilik ve
   Güvenlik bölümünde **Yine de Aç** seçeneğini kullanın.
4. Finder'da bir G-code dosyası seçip boşluk tuşuna basın.

**Kullanım:** Döndürmek için sürükleyin. Taşımak için trackpad'de iki parmağınızı
kaydırın ya da farede sağ tuşla sürükleyin. Yakınlaştırmak için iki parmağınızı
açıp kapatın ya da fare tekerleğini çevirin. Çift tıklama her şeyi gösterir.
Sağdaki kaydırıcı katmanları, CNC dosyalarında programın ilerleyişini gösterir.

**Dosya türleri:** `.gcode` `.gco` `.g` `.gc` `.bgcode` `.nc` `.cnc` `.ngc` `.tap`
`.mpf` `.eia` `.ptp`. Bu uzantıların bazıları başka dosyalarda da kullanılır, örneğin
`.nc` NetCDF verisi olabilir. Dosya G-code değilse önizleme bunu söyler.

**Sınırlar:** Değişkenler, makrolar, alt programlar ve döngüler çalıştırılmaz.
Döndürülmüş koordinatlar, döner eksenler ve torna komutları desteklenmez. Resimde bir
şey eksikse üstteki turuncu yazı bunu söyler. Çok büyük dosyalar sadeleştirilir. Bir
programın makinede güvenle çalışacağına bu önizlemeye bakarak karar vermeyin.

**İletişim:** [Issues](../../issues) sayfası veya furkansaribogaci@gmail.com
