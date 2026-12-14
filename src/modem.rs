// made by CasualArclamp
//! The two modems that send `.rnei` files: DecDSSS and DecHAMDRM.
//!
//! Both programs read the same format (version 2: first line `RNEI 2`, then a
//! `modem` line). Each one has its own settings and its own `Bundle` type; this
//! module keeps one set of settings for each modem, so a change of the Modem
//! switch does not lose the settings of the other one.
//!
//! The format, the checks and the air times come from the modems' own code
//! (`decdsss_link::carousel` and `hamdrm_engine::rnei`), so the maker always
//! agrees with the transmitter.

use decdsss_link::carousel as dsss;
use hamdrm_engine::rnei as ham;

/// A file of a carousel: its name and its bytes.
pub type NamedFile = (String, Vec<u8>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modem {
    Dsss,
    Hamdrm,
}

impl Modem {
    pub const fn label(self) -> &'static str {
        match self {
            Modem::Dsss => "DecDSSS",
            Modem::Hamdrm => "DecHAMDRM",
        }
    }

    pub fn from_key(key: &str) -> Option<Modem> {
        match key {
            "decdsss" | "dsss" => Some(Modem::Dsss),
            "hamdrm" | "dechamdrm" => Some(Modem::Hamdrm),
            _ => None,
        }
    }
}

/// The settings of both modems, and which one is in use. The `files` of the
/// two bundles stay empty: the files are given to each call.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub modem: Modem,
    pub dsss: dsss::Bundle,
    pub ham: ham::Bundle,
}

/// The settings that RNEI uses on DecDSSS (its `docs/RXSTATS.md`).
fn dsss_rnei() -> dsss::Bundle {
    dsss::Bundle {
        call: "RNEI".into(),
        profile: decdsss_core::Profile::W4000,
        mode: decdsss_core::Mode::from_name("ds2-3/4").expect("the mode exists"),
        depth: 4,
        repeat: 2,
        parity: 25.0,
        resync: 60.0,
        wfid: false,
        files: Vec::new(),
    }
}

impl Settings {
    pub fn new(modem: Modem) -> Settings {
        Settings {
            modem,
            dsss: dsss_rnei(),
            ham: ham::Bundle::rnei(Vec::new()),
        }
    }

    /// The callsign of the modem in use.
    pub fn call_mut(&mut self) -> &mut String {
        match self.modem {
            Modem::Dsss => &mut self.dsss.call,
            Modem::Hamdrm => &mut self.ham.call,
        }
    }

    pub fn repeat_mut(&mut self) -> &mut usize {
        match self.modem {
            Modem::Dsss => &mut self.dsss.repeat,
            Modem::Hamdrm => &mut self.ham.repeat,
        }
    }

    pub fn repeat(&self) -> usize {
        match self.modem {
            Modem::Dsss => self.dsss.repeat,
            Modem::Hamdrm => self.ham.repeat,
        }
        .max(1)
    }

    pub fn wfid_mut(&mut self) -> &mut bool {
        match self.modem {
            Modem::Dsss => &mut self.dsss.wfid,
            Modem::Hamdrm => &mut self.ham.wfid,
        }
    }

    /// True if HamDRM's EasyPal file scheme (Reed–Solomon) is in use: it keeps
    /// 3 characters of an extension.
    pub fn cuts_extensions(&self) -> bool {
        self.modem == Modem::Hamdrm && self.ham.sup.is_none() && self.ham.rs > 0
    }

    /// The bytes of the `.rnei` file for these files, or what stops it.
    pub fn write(&self, files: Vec<NamedFile>) -> Result<Vec<u8>, String> {
        match self.modem {
            Modem::Dsss => {
                let b = self.dsss_bundle(files)?;
                Ok(b.write())
            }
            Modem::Hamdrm => {
                let b = self.ham_bundle(files)?;
                Ok(b.write())
            }
        }
    }

    fn dsss_bundle(&self, files: Vec<NamedFile>) -> Result<dsss::Bundle, String> {
        let b = dsss::Bundle {
            call: decdsss_phy::codes::normalise_call(&self.dsss.call)
                .ok_or("enter a callsign: letters, digits and /, up to 9")?,
            repeat: self.dsss.repeat.max(1),
            files,
            ..self.dsss.clone()
        };
        b.check()?;
        Ok(b)
    }

    fn ham_bundle(&self, files: Vec<NamedFile>) -> Result<ham::Bundle, String> {
        let b = ham::Bundle {
            call: self.ham.call.trim().to_ascii_uppercase(),
            repeat: self.ham.repeat.max(1),
            files,
            ..self.ham.clone()
        };
        b.check()?;
        Ok(b)
    }

    /// Seconds on the air of one pass of each file, and of the whole carousel
    /// (all passes, with the start and the end of the transmission).
    pub fn times(&self, files: &[NamedFile]) -> Result<(Vec<f64>, f64), String> {
        match self.modem {
            Modem::Dsss => {
                let b = self.dsss_bundle(files.to_vec())?;
                let spec = b.spec(0)?;
                let lens: Vec<usize> = files
                    .iter()
                    .map(|(n, d)| dsss::pack(n, d).0.len())
                    .collect();
                let each = lens
                    .iter()
                    .map(|&n| dsss::pass_seconds(&spec, n))
                    .collect::<Result<Vec<f64>, String>>()?;
                let total = dsss::carousel_timeline(&spec, &lens)?.seconds();
                Ok((each, total))
            }
            Modem::Hamdrm => {
                let b = self.ham_bundle(files.to_vec())?;
                b.timeline()
                    .ok_or_else(|| "this bandwidth cannot carry this mode".to_string())
            }
        }
    }
}

/// Bytes that do not compress (a picture's do not either), the same each time.
pub fn noise(len: usize) -> Vec<u8> {
    let mut x: u32 = 0x1234_5678;
    (0..len)
        .map(|_| {
            // xorshift32
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x >> 24) as u8
        })
        .collect()
}

/// The modem of a `.rnei` file, from its first lines, if it is one.
pub fn modem_of(bytes: &[u8]) -> Option<Modem> {
    if bytes.starts_with(b"DECDSSS-RNEI 1") {
        return Some(Modem::Dsss);
    }
    if !bytes.starts_with(b"RNEI 2") {
        return None;
    }
    let head = &bytes[..bytes.len().min(4096)];
    let head = String::from_utf8_lossy(head);
    head.lines()
        .take_while(|l| !l.is_empty())
        .find_map(|l| l.strip_prefix("modem="))
        .and_then(Modem::from_key)
}

/// Reads a `.rnei` file of either modem: the settings it holds (the other
/// modem's settings stay as they are in `base`) and its files.
pub fn read(bytes: &[u8], base: &Settings) -> Result<(Settings, Vec<NamedFile>), String> {
    let mut s = base.clone();
    match modem_of(bytes) {
        Some(Modem::Dsss) => {
            let mut b = dsss::Bundle::read(bytes)?;
            let files = std::mem::take(&mut b.files);
            s.modem = Modem::Dsss;
            s.dsss = b;
            Ok((s, files))
        }
        Some(Modem::Hamdrm) => {
            let mut b = ham::Bundle::read(bytes)?;
            let files = std::mem::take(&mut b.files);
            s.modem = Modem::Hamdrm;
            s.ham = b;
            Ok((s, files))
        }
        None if bytes.starts_with(b"RNEI 2") => {
            Err("this .rnei file is for a modem that this maker does not know".into())
        }
        None => Err("not a .rnei file".into()),
    }
}

/// The pictures that a page names, beside it in its folder.
pub fn pictures_of(page: &std::path::Path) -> std::io::Result<Vec<std::path::PathBuf>> {
    dsss::pictures_of(page)
}

/// A page saved from a browser has lost the first value of its statistics; this
/// puts it back (`None` if the page needs no repair).
pub fn repair_page(page: &[u8]) -> Option<Vec<u8>> {
    dsss::repair_page(page)
}

/// True if a receiver writes statistics for a file of this name.
pub fn has_stats(name: &str) -> bool {
    hamdrm_data::rxstats::target(name).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files() -> Vec<NamedFile> {
        vec![
            (
                "RNEI-t.html".into(),
                b"<html><img src=\"RNEI-t-1.jpg\"></html>".to_vec(),
            ),
            ("RNEI-t-1.jpg".into(), noise(3000)),
        ]
    }

    #[test]
    fn each_modem_reads_back_what_it_wrote() {
        for modem in [Modem::Dsss, Modem::Hamdrm] {
            let s = Settings::new(modem);
            let bytes = s.write(files()).unwrap();
            assert_eq!(modem_of(&bytes), Some(modem));
            let (back, f) = read(&bytes, &Settings::new(Modem::Dsss)).unwrap();
            assert_eq!(back.modem, modem);
            assert_eq!(f, files());
        }
    }

    #[test]
    fn the_settings_of_the_other_modem_stay() {
        let mut base = Settings::new(Modem::Dsss);
        base.dsss.repeat = 5;
        let mut ham = Settings::new(Modem::Hamdrm);
        ham.ham.repeat = 3;
        let bytes = ham.write(files()).unwrap();
        let (s, _) = read(&bytes, &base).unwrap();
        assert_eq!(
            (s.modem, s.ham.repeat, s.dsss.repeat),
            (Modem::Hamdrm, 3, 5)
        );
    }

    #[test]
    fn a_larger_file_takes_longer() {
        for modem in [Modem::Dsss, Modem::Hamdrm] {
            let s = Settings::new(modem);
            let t = |n| s.times(&[("RNEI-a.avif".to_string(), noise(n))]).unwrap().1;
            let (a, b) = (t(2000), t(20000));
            assert!(b > a && a > 0.0, "{modem:?}: {a} s, {b} s");
            let (each, total) = s.times(&files()).unwrap();
            assert_eq!(each.len(), 2);
            assert!(total > each.iter().sum::<f64>() * s.repeat() as f64 * 0.99);
        }
    }
}
