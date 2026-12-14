<!-- made by CasualArclamp -->
# Use the RNEI maker

## The window

1. Click *Choose…* and select the page (`.html`), or drop the page on the window.
2. The maker adds the pictures that the page names, if they are in the same folder.
   *Add…* adds more files. ▲ moves a file earlier. ✖ removes it.
3. Select the modem: *DecDSSS* or *DecHAMDRM*. Set the callsign and the mode.
4. Optional: make the pictures smaller (see below).
5. Click *Save .rnei…*.

*Open .rnei…* opens a `.rnei` file of either modem to change it. The modem of the
file becomes the modem of the window. The settings of the other modem stay.

Marks beside a file:

- *found in page*: the maker added the file because the page names it.
- *no statistics*: the name does not start with `RNEI`, `RCAR` or `SWRG`, so a
  receiver writes no statistics file for it.
- *repaired* (beside the page): the page was saved from a browser. Such a copy has
  lost the first value of `data00`, and its script stops. The maker puts the value
  back in the copy in the `.rnei` file. Your file does not change.

The bar at the bottom shows each file in each pass, as wide as its time on the air.
The line below it gives the time of one pass, the bytes of all files and the time of
the whole carousel.

## The transcoder

The line *Transcode* on top of the pictures has these controls:

| Control | Function |
|---|---|
| off / AVIF / WebP | The pictures go as they are, or as AVIF or WebP. |
| fit to | The air time of the whole carousel, with all passes. |
| Fit | Finds the highest quality at which the carousel lasts this time or less. All pictures get the same quality. |
| max | The longest side of each picture after the transcoder (*as is* keeps the size). |

Each picture row then shows:

- the bytes before → the bytes after (green),
- a quality slider: 1 is the smallest file; the picture is made again when you
  release the slider,
- its seconds in each pass.

Put the pointer on a row to see the picture before and after, side by side. The
"after" picture is the decoded file, which is what the listener gets.

The pictures get new names: `RNEI-demo-1.jpg` becomes `RNEI-demo-1.avif`. The page in
the `.rnei` file links to the new names. The maker changes a name only where it
stands alone, so `RNEI-1.jpg` does not change inside `RNEI-11.jpg`.

All current browsers show AVIF and WebP. EasyPal shows neither: use the transcoder
only for pages that the listener opens in a browser.

**HamDRM with Reed–Solomon**: the EasyPal file scheme keeps 3 characters of an
extension, so `.avif` and `.webp` arrive as `.avi` and `.web`, and a browser does not
show them. The maker shows a warning. Set Reed–Solomon off, or use SuperHAMDRM.

### How Fit works

1. Fit encodes each picture at the qualities 1, 10, 25, 40, 55, 70 and 85.
2. It finds the highest common quality whose air time fits, with the sizes between
   the samples from the log of the size.
3. It encodes each picture at that quality and computes the real air time. If the
   time is too long, it lowers the quality by 1 and tries again.

The air time comes from the code of the modem (`carousel_timeline` of DecDSSS,
`Bundle::timeline` of DecHAMDRM). It is the time that the bar shows.

If no quality fits, the note says how long the carousel is at quality 1. Then select
a smaller *max* size, fewer passes or a faster mode.

*Measured* (2026-12-14, the three demo pictures of 320 × 180, 32.6 kB as JPEG):

| Modem and mode | Target | Result |
|---|---|---|
| DecHAMDRM, SuperHAMDRM 3, 4 kHz, 2 passes, AVIF | 4 min | quality 21, 15.1 kB, 3 min 54 s |
| DecDSSS, 4 kHz RNEI, DS2 ¾, 2 passes, WebP | 4 min | quality 6, 3 min 57 s |
| DecDSSS, the same, WebP | 3 min | does not fit: 3 min 11 s at quality 1 |

The files from the first two rows went through the transmitter and the receiver of
each modem, with no noise. All files arrived. A browser showed the received AVIF page
with its pictures. DecHAMDRM wrote 233.4 s of audio and DecDSSS 239.3 s: the DecDSSS
transmitter adds about 2 s that its timeline does not count.

## The command line

```
rnei-maker [PAGE.html | FILE.rnei] [options]
```

| Option | Function |
|---|---|
| `--modem decdsss` or `hamdrm` | The modem of a new file (DecDSSS if not given). |
| `--transcode avif` or `webp` | Switch the transcoder on. |
| `--max-side PX` | The longest side of the pictures. |
| `--fit SECONDS` | Fit the pictures to this air time when the window opens (AVIF if no `--transcode`). |
| `--save OUT.rnei` | Save when the transcoder is ready, then close. |
| `--screenshot OUT.png` | Save a picture of the window, then close. `--after SECS` waits first, `--hover ROW` shows the preview of a row. |

Example, without a person at the window:

```
rnei-maker RNEI-demo.html --modem hamdrm --fit 240 --save show.rnei
```

## Code

- `src/modem.rs`: the settings of the two modems, read and write, air times.
- `src/transcode.rs`: AVIF and WebP, the fit, the change of the page links.
- `src/app.rs`: the window.

The modem code is a git dependency, pinned to a commit of each repository in
`Cargo.toml`. Change the pin when the `.rnei` format or the timeline of a modem
changes.
