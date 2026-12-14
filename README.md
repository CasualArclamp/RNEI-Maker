<!-- made by CasualArclamp -->
<p align="center"><img src="assets/rnei-maker-256.png" width="96" alt="RNEI maker icon: a page with lines of text and a picture, and two radio waves"></p>

# RNEI maker

[![release](https://img.shields.io/github/v/release/CasualArclamp/RNEI-Maker?logo=github&label=release)](https://github.com/CasualArclamp/RNEI-Maker/releases/latest) [![downloads](https://img.shields.io/github/downloads/CasualArclamp/RNEI-Maker/total?logo=github&label=downloads)](https://github.com/CasualArclamp/RNEI-Maker/releases)

If this software is useful to you, please think about a [donation through PayPal](https://www.paypal.me/Arclamp).

RNEI maker puts a radiogram page, its pictures and the transmit settings into one
`.rnei` file. [DecDSSS](https://github.com/CasualArclamp/DecDSSS) and
[DecHAMDRM](https://github.com/CasualArclamp/DecHAMDRM) load that file and send it as a
carousel: pass 1 of all files, then pass 2. This program does not transmit.

![RNEI maker with AVIF pictures fitted to 4 minutes on DecHAMDRM](docs/images/maker-avif.png)

- One window for both modems: a *Modem* switch picks DecDSSS or DecHAMDRM (HamDRM or
  SuperHAMDRM), and the settings of each.
- The pictures that the page names come with it. A page saved from a browser is
  repaired, so its statistics script runs.
- Optional transcoder: the pictures become AVIF or WebP. *Fit* finds the highest
  quality at which the whole carousel fits an air time. A row shows the picture
  before and after. The page links change to the new names.
- A bar shows each file in each pass, as wide as its time on the air. The times come
  from the code of the modems.

## Get it

Download `rnei-maker-vX.exe` from the [latest release](https://github.com/CasualArclamp/RNEI-Maker/releases/latest).
It runs on 64-bit Windows 10 and 11 and needs nothing installed. Rename it
`rnei-maker.exe` and put it beside `dechamdrm-gui.exe`, so that DecHAMDRM finds it.

Or build it with Rust 1.100 or later:

```
cargo run --release -- docs/radiogram/RNEI-demo.html
```

For a Windows exe that needs nothing installed, run
`powershell -ExecutionPolicy Bypass -File scripts\build-portable.ps1`. Put
`rnei-maker.exe` beside `dechamdrm-gui.exe`, and DecHAMDRM opens it with *Change in
RNEI maker*.

## Documents

- [docs/USAGE.md](docs/USAGE.md): the window, the transcoder, the command line.
- The `.rnei` format and the reception statistics: `docs/RXSTATS.md` in
  [DecHAMDRM](https://github.com/CasualArclamp/DecHAMDRM/blob/main/docs/RXSTATS.md)
  and in [DecDSSS](https://github.com/CasualArclamp/DecDSSS/blob/main/docs/RXSTATS.md).

## Licence

GPL-3.0-or-later. The RNEI idea and the statistics rule are from
[EasyDRF](https://github.com/DazDSP/EasyDRF) by Daz Man. AVIF: rav1e (through ravif)
and av1oxide. WebP: libwebp.
