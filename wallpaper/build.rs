//! Embeds the Windows resources: the windmill icon, a manifest (modern controls, no admin
//! rights, DPI aware) and version info (the name Task Manager and Explorer show).
//!
//! No resource compiler is needed: the resources are written here directly, as a COFF object
//! with a `.rsrc` section for the GNU linker, or as a `.res` file for the MSVC linker.

use std::path::PathBuf;

#[path = "src/icon.rs"]
mod icon;

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RT_VERSION: u16 = 16;
const RT_MANIFEST: u16 = 24;
const LANG: u16 = 0x0407; // German (Germany)

const ICON_SIZES: [usize; 8] = [16, 20, 24, 32, 40, 48, 64, 256];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/icon.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let resources = resources();
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    let path = if msvc {
        let p = out.join("windmuehle.res");
        std::fs::write(&p, res_file(&resources)).unwrap();
        p
    } else {
        let p = out.join("windmuehle-rsrc.o");
        std::fs::write(&p, coff_object(&resources)).unwrap();
        p
    };
    println!("cargo:rustc-link-arg-bins={}", path.display());
}

struct Resource {
    kind: u16,
    id: u16,
    data: Vec<u8>,
}

fn resources() -> Vec<Resource> {
    let mut list = Vec::new();
    let mut group = Vec::new();
    group.extend_from_slice(&0u16.to_le_bytes());
    group.extend_from_slice(&1u16.to_le_bytes());
    group.extend_from_slice(&(ICON_SIZES.len() as u16).to_le_bytes());
    for (i, &s) in ICON_SIZES.iter().enumerate() {
        let data = icon_dib(s);
        let id = i as u16 + 1;
        let dim = if s >= 256 { 0 } else { s as u8 };
        group.extend_from_slice(&[dim, dim, 0, 0]);
        group.extend_from_slice(&1u16.to_le_bytes());
        group.extend_from_slice(&32u16.to_le_bytes());
        group.extend_from_slice(&(data.len() as u32).to_le_bytes());
        group.extend_from_slice(&id.to_le_bytes());
        list.push(Resource { kind: RT_ICON, id, data });
    }
    list.push(Resource { kind: RT_GROUP_ICON, id: 1, data: group });
    list.push(Resource { kind: RT_VERSION, id: 1, data: version_info() });
    list.push(Resource { kind: RT_MANIFEST, id: 1, data: manifest().into_bytes() });
    list
}

/// One icon image: BITMAPINFOHEADER (double height), bottom-up BGRA pixels, empty AND mask.
fn icon_dib(s: usize) -> Vec<u8> {
    let bgra = icon::windmill_bgra(s);
    let mask_row = s.div_ceil(32) * 4;
    let mut d = Vec::new();
    for v in [40u32, s as u32, 2 * s as u32] {
        d.extend_from_slice(&v.to_le_bytes());
    }
    d.extend_from_slice(&1u16.to_le_bytes());
    d.extend_from_slice(&32u16.to_le_bytes());
    for v in [0u32, (s * s * 4 + mask_row * s) as u32, 0, 0, 0, 0] {
        d.extend_from_slice(&v.to_le_bytes());
    }
    for y in (0..s).rev() {
        d.extend_from_slice(&bgra[y * s * 4..(y + 1) * s * 4]);
    }
    d.extend(std::iter::repeat_n(0u8, mask_row * s));
    d
}

fn manifest() -> String {
    let v = version();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="Windmuehle" version="{}.{}.{}.0" processorArchitecture="*"/>
  <description>Windmuehle</description>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}}"/>
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true</dpiAware>
    </windowsSettings>
  </application>
</assembly>
"#,
        v[0], v[1], v[2]
    )
}

fn version() -> [u16; 3] {
    let v = std::env::var("CARGO_PKG_VERSION").unwrap();
    // Purely numeric Windows file version: drop a prerelease/build suffix (`1.2.0-preview.7`).
    let core = v.split(['-', '+']).next().unwrap_or("");
    let mut parts = core.split('.').map(|p| p.parse().unwrap_or(0));
    [parts.next().unwrap_or(0), parts.next().unwrap_or(0), parts.next().unwrap_or(0)]
}

// ---- version info -------------------------------------------------------------------------

fn utf16z(s: &str) -> Vec<u8> {
    s.encode_utf16().chain(std::iter::once(0)).flat_map(|c| c.to_le_bytes()).collect()
}

fn pad4(b: &mut Vec<u8>) {
    while b.len() % 4 != 0 {
        b.push(0);
    }
}

/// One VS_VERSIONINFO block: header, key, value, children (each 4-byte aligned).
fn block(key: &str, value: &[u8], value_len: u16, text: bool, children: &[Vec<u8>]) -> Vec<u8> {
    let mut b = vec![0u8; 6];
    b[2..4].copy_from_slice(&value_len.to_le_bytes());
    b[4..6].copy_from_slice(&(text as u16).to_le_bytes());
    b.extend(utf16z(key));
    pad4(&mut b);
    b.extend_from_slice(value);
    for c in children {
        pad4(&mut b);
        b.extend_from_slice(c);
    }
    let len = b.len() as u16;
    b[0..2].copy_from_slice(&len.to_le_bytes());
    b
}

fn version_info() -> Vec<u8> {
    let [a, b, c] = version();
    let text = format!("{a}.{b}.{c}");
    let ms = ((a as u32) << 16) | b as u32;
    let ls = (c as u32) << 16;
    let mut fixed = Vec::new();
    for v in [0xFEEF04BDu32, 0x0001_0000, ms, ls, ms, ls, 0x3F, 0, 0x0004_0004, 1, 0, 0, 0] {
        fixed.extend_from_slice(&v.to_le_bytes());
    }
    let string = |k: &str, v: &str| {
        let value = utf16z(v);
        block(k, &value, (value.len() / 2) as u16, true, &[])
    };
    let strings = [
        string("FileDescription", "Windmühle"),
        string("FileVersion", &text),
        string("InternalName", "Windmuehle"),
        string("OriginalFilename", "Windmuehle.exe"),
        string("ProductName", "Windmühle"),
        string("ProductVersion", &text),
        string("Comments", "Live-Hintergrundbild für Windows: https://github.com/TeaAge/live-desktop-wallpaper"),
    ];
    let table = block(&format!("{LANG:04X}04B0"), &[], 0, true, &strings);
    let string_info = block("StringFileInfo", &[], 0, true, &[table]);
    let mut translation = Vec::new();
    translation.extend_from_slice(&LANG.to_le_bytes());
    translation.extend_from_slice(&1200u16.to_le_bytes());
    let var = block("Translation", &translation, 4, false, &[]);
    let var_info = block("VarFileInfo", &[], 0, true, &[var]);
    block("VS_VERSION_INFO", &fixed, fixed.len() as u16, false, &[string_info, var_info])
}

// ---- containers ---------------------------------------------------------------------------

/// `.res` file for the MSVC linker: an empty entry, then one header plus data per resource.
fn res_file(list: &[Resource]) -> Vec<u8> {
    let mut f = Vec::new();
    let entry = |f: &mut Vec<u8>, kind: u16, id: u16, lang: u16, data: &[u8]| {
        f.extend_from_slice(&(data.len() as u32).to_le_bytes());
        f.extend_from_slice(&32u32.to_le_bytes());
        for v in [0xFFFFu16, kind, 0xFFFF, id] {
            f.extend_from_slice(&v.to_le_bytes());
        }
        f.extend_from_slice(&0u32.to_le_bytes()); // data version
        f.extend_from_slice(&0x1030u16.to_le_bytes()); // memory flags
        f.extend_from_slice(&lang.to_le_bytes());
        f.extend_from_slice(&0u32.to_le_bytes()); // version
        f.extend_from_slice(&0u32.to_le_bytes()); // characteristics
        f.extend_from_slice(data);
        pad4(f);
    };
    entry(&mut f, 0, 0, 0, &[]);
    f[20..22].copy_from_slice(&0u16.to_le_bytes()); // the leading empty entry has no memory flags
    for r in list {
        entry(&mut f, r.kind, r.id, LANG, &r.data);
    }
    f
}

/// COFF object with one `.rsrc` section (resource directory tree plus data), as `windres`
/// writes it. The data entries hold image-relative addresses, fixed up by relocations.
fn coff_object(list: &[Resource]) -> Vec<u8> {
    let mut kinds: Vec<u16> = list.iter().map(|r| r.kind).collect();
    kinds.sort_unstable();
    kinds.dedup();
    let by_kind = |k: u16| {
        let mut v: Vec<&Resource> = list.iter().filter(|r| r.kind == k).collect();
        v.sort_by_key(|r| r.id);
        v
    };

    // Layout: root dir, one dir per type, one language dir per resource, data entries, data.
    let dir_size = |entries: usize| 16 + 8 * entries;
    let root = dir_size(kinds.len());
    let mut type_dirs = Vec::new();
    let mut at = root;
    for &k in &kinds {
        type_dirs.push(at);
        at += dir_size(by_kind(k).len());
    }
    let ordered: Vec<&Resource> = kinds.iter().flat_map(|&k| by_kind(k)).collect();
    let lang_dirs: Vec<usize> = (0..ordered.len()).map(|i| at + i * dir_size(1)).collect();
    at += ordered.len() * dir_size(1);
    let data_entries: Vec<usize> = (0..ordered.len()).map(|i| at + i * 16).collect();
    at += ordered.len() * 16;
    let mut data_at = Vec::new();
    for r in &ordered {
        at = at.div_ceil(8) * 8;
        data_at.push(at);
        at += r.data.len();
    }
    let size = at.div_ceil(8) * 8;

    let mut sec = vec![0u8; size];
    let put32 = |sec: &mut Vec<u8>, at: usize, v: u32| sec[at..at + 4].copy_from_slice(&v.to_le_bytes());
    let dir = |sec: &mut Vec<u8>, at: usize, ids: usize| sec[at + 14..at + 16].copy_from_slice(&(ids as u16).to_le_bytes());
    dir(&mut sec, 0, kinds.len());
    let mut n = 0;
    for (t, &k) in kinds.iter().enumerate() {
        put32(&mut sec, 16 + 8 * t, k as u32);
        put32(&mut sec, 16 + 8 * t + 4, 0x8000_0000 | type_dirs[t] as u32);
        let items = by_kind(k);
        dir(&mut sec, type_dirs[t], items.len());
        for (j, r) in items.iter().enumerate() {
            let e = type_dirs[t] + 16 + 8 * j;
            put32(&mut sec, e, r.id as u32);
            put32(&mut sec, e + 4, 0x8000_0000 | lang_dirs[n] as u32);
            dir(&mut sec, lang_dirs[n], 1);
            put32(&mut sec, lang_dirs[n] + 16, LANG as u32);
            put32(&mut sec, lang_dirs[n] + 20, data_entries[n] as u32);
            put32(&mut sec, data_entries[n], data_at[n] as u32); // + section RVA (relocation)
            put32(&mut sec, data_entries[n] + 4, r.data.len() as u32);
            sec[data_at[n]..data_at[n] + r.data.len()].copy_from_slice(&r.data);
            n += 1;
        }
    }

    let header = 20 + 40;
    let relocs_at = header + size;
    let symbols_at = relocs_at + 10 * ordered.len();
    let mut f = Vec::new();
    f.extend_from_slice(&0x8664u16.to_le_bytes()); // AMD64
    f.extend_from_slice(&1u16.to_le_bytes()); // sections
    f.extend_from_slice(&0u32.to_le_bytes()); // time stamp
    f.extend_from_slice(&(symbols_at as u32).to_le_bytes());
    f.extend_from_slice(&1u32.to_le_bytes()); // symbols
    f.extend_from_slice(&0u16.to_le_bytes()); // optional header
    f.extend_from_slice(&0u16.to_le_bytes()); // characteristics
    f.extend_from_slice(b".rsrc\0\0\0");
    for v in [0u32, 0, size as u32, header as u32, relocs_at as u32, 0] {
        f.extend_from_slice(&v.to_le_bytes());
    }
    f.extend_from_slice(&(ordered.len() as u16).to_le_bytes());
    f.extend_from_slice(&0u16.to_le_bytes());
    f.extend_from_slice(&0x4000_0040u32.to_le_bytes()); // initialized data, readable
    f.extend_from_slice(&sec);
    for &e in &data_entries {
        f.extend_from_slice(&(e as u32).to_le_bytes());
        f.extend_from_slice(&0u32.to_le_bytes()); // symbol 0: the section
        f.extend_from_slice(&3u16.to_le_bytes()); // IMAGE_REL_AMD64_ADDR32NB
    }
    f.extend_from_slice(b".rsrc\0\0\0");
    f.extend_from_slice(&0u32.to_le_bytes()); // value
    f.extend_from_slice(&1i16.to_le_bytes()); // section 1
    f.extend_from_slice(&0u16.to_le_bytes()); // type
    f.push(3); // IMAGE_SYM_CLASS_STATIC
    f.push(0); // aux symbols
    f.extend_from_slice(&4u32.to_le_bytes()); // empty string table
    f
}
