//! The resources `puy build` puts in a Windows executable (`docs/spec/build.md` 3.3): the icon,
//! the version information and the manifest. Their forms are those Windows documents
//! (`GRPICONDIR`, `VS_VERSIONINFO`, the application manifest).

use super::rsrc::{Key, Leaf, RT_GROUP_ICON, RT_ICON, RT_MANIFEST, RT_VERSION, Tree};

/// The language of the resources `puy build` makes: English (United States).
const LANGUAGE: u16 = 0x0409;

/// An image of an icon: the size Windows is told and the bytes (a PNG or a bitmap).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IconImage {
    /// Width and height in pixels (256 is written 0 in the directory)
    pub width: u32,
    pub height: u32,
    pub colors: u8,
    pub planes: u16,
    pub bit_count: u16,
    pub data: Vec<u8>,
}

/// An icon read from `icon` (`docs/spec/build.md` 3.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Icon {
    /// A PNG, as one image (its size from `IHDR`)
    Png(IconImage),
    /// The images of an ICO file
    Ico(Vec<IconImage>),
}

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// The icon in the bytes of a PNG or an ICO file, or why it cannot be one.
pub fn read_icon(bytes: &[u8]) -> Result<Icon, &'static str> {
    if bytes.starts_with(PNG_SIGNATURE) {
        // The signature, the length and the type of the first chunk, then its width and height
        if bytes.get(12..16) != Some(b"IHDR") {
            return Err("the PNG image has no header (`IHDR`)");
        }
        let be = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().expect("4 bytes"));
        if bytes.len() < 24 {
            return Err("the PNG image is cut short");
        }
        return Ok(Icon::Png(IconImage {
            width: be(16),
            height: be(20),
            colors: 0,
            planes: 1,
            bit_count: 32,
            data: bytes.to_vec(),
        }));
    }
    let u16_at = |at: usize| {
        bytes
            .get(at..at + 2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
    };
    if u16_at(0) != Some(0) || u16_at(2) != Some(1) {
        return Err("it is neither a PNG image nor an ICO file");
    }
    const SHORT: &str = "the ICO file is cut short";
    let count = u16_at(4).ok_or(SHORT)? as usize;
    if count == 0 {
        return Err("the ICO file has no images");
    }
    let mut images = Vec::with_capacity(count);
    for i in 0..count {
        let e = bytes.get(6 + 16 * i..6 + 16 * (i + 1)).ok_or(SHORT)?;
        let size = |b: u8| if b == 0 { 256 } else { u32::from(b) };
        let word = |at: usize| u32::from_le_bytes(e[at..at + 4].try_into().expect("4 bytes"));
        let (len, offset) = (word(8) as usize, word(12) as usize);
        let data = offset
            .checked_add(len)
            .and_then(|end| bytes.get(offset..end))
            .ok_or(SHORT)?;
        images.push(IconImage {
            width: size(e[0]),
            height: size(e[1]),
            colors: e[2],
            planes: u16::from_le_bytes([e[4], e[5]]),
            bit_count: u16::from_le_bytes([e[6], e[7]]),
            data: data.to_vec(),
        });
    }
    Ok(Icon::Ico(images))
}

/// The version information (`VS_VERSIONINFO`; `docs/spec/build.md` 3.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionInfo {
    /// `MAJOR.MINOR.PATCH` of the version, each at most 65535
    pub numbers: [u16; 3],
    /// The strings, by name, in the order written
    pub strings: Vec<(&'static str, String)>,
}

/// What `puy build` puts in the resources of one executable.
pub struct Resources {
    pub icon: Option<Icon>,
    /// The bytes of `VS_VERSIONINFO` ([`version_info`])
    pub version: Vec<u8>,
    pub manifest: String,
}

/// A package version as numbers for the fixed fields and as text for the version strings.
pub struct Version<'a> {
    pub numbers: [u64; 3],
    pub text: &'a str,
}

/// The package and executable settings used to make Windows resources.
pub struct ResourceOptions<'a> {
    pub package_name: Option<&'a str>,
    pub description: Option<&'a str>,
    pub version: Option<Version<'a>>,
    pub program_name: &'a str,
    pub file_name: &'a str,
    pub product_name: Option<&'a str>,
    pub company: Option<&'a str>,
    pub copyright: Option<&'a str>,
    pub dpi_aware: Option<bool>,
    pub require_admin: Option<bool>,
    pub icon: Option<Icon>,
}

/// Why the Windows version resource cannot be made.
#[derive(Debug, PartialEq, Eq)]
pub enum ResourceError {
    VersionOutOfRange,
    VersionInfoTooLong,
}

/// Builds the Windows resources of a program (`docs/spec/build.md` 3.3–3.4).
pub fn windows_resources(options: ResourceOptions<'_>) -> Result<Resources, ResourceError> {
    let (major_minor_patch, text) = options.version.map_or(([0, 0, 0], "0.0.0"), |version| {
        (version.numbers, version.text)
    });
    let [major, minor, patch] = major_minor_patch.map(u16::try_from);
    let (Ok(major), Ok(minor), Ok(patch)) = (major, minor, patch) else {
        return Err(ResourceError::VersionOutOfRange);
    };
    let product = options
        .product_name
        .or(options.package_name)
        .unwrap_or(options.program_name);
    let strings = [
        ("CompanyName", options.company),
        ("FileDescription", options.description),
        ("FileVersion", Some(text)),
        ("InternalName", Some(options.program_name)),
        ("LegalCopyright", options.copyright),
        ("OriginalFilename", Some(options.file_name)),
        ("ProductName", Some(product)),
        ("ProductVersion", Some(text)),
    ]
    .into_iter()
    .filter_map(|(name, value)| {
        value
            .filter(|v| !v.is_empty())
            .map(|v| (name, v.to_owned()))
    })
    .collect();
    let version = version_info(&VersionInfo {
        numbers: [major, minor, patch],
        strings,
    })
    .ok_or(ResourceError::VersionInfoTooLong)?;
    Ok(Resources {
        icon: options.icon,
        version,
        manifest: puy_host::windows_manifest(
            options.dpi_aware.unwrap_or(true),
            options.require_admin.unwrap_or(false),
        ),
    })
}

/// Replaces the icons, the version information and the manifest of `tree` with `r` (an icon
/// only when one is given); the other resources stay.
pub fn apply(tree: &mut Tree, r: &Resources) {
    let one = |data: Vec<u8>| {
        [(Key::Id(LANGUAGE), Leaf { data, codepage: 0 })]
            .into_iter()
            .collect()
    };
    if let Some(icon) = &r.icon {
        let images = match icon {
            Icon::Png(image) => std::slice::from_ref(image),
            Icon::Ico(images) => images.as_slice(),
        };
        let icons = tree.entry(Key::Id(RT_ICON)).or_default();
        icons.clear();
        let mut group = Vec::with_capacity(6 + 14 * images.len());
        group.extend_from_slice(&[0, 0, 1, 0]);
        group.extend_from_slice(&(images.len() as u16).to_le_bytes());
        for (i, image) in images.iter().enumerate() {
            let id = i as u16 + 1;
            // 256 and more are written 0, as in an ICO file
            let side = |n: u32| if n >= 256 { 0 } else { n as u8 };
            group.extend_from_slice(&[side(image.width), side(image.height), image.colors, 0]);
            group.extend_from_slice(&image.planes.to_le_bytes());
            group.extend_from_slice(&image.bit_count.to_le_bytes());
            group.extend_from_slice(&(image.data.len() as u32).to_le_bytes());
            group.extend_from_slice(&id.to_le_bytes());
            icons.insert(Key::Id(id), one(image.data.clone()));
        }
        let groups = tree.entry(Key::Id(RT_GROUP_ICON)).or_default();
        groups.clear();
        groups.insert(Key::Id(1), one(group));
    }
    let versions = tree.entry(Key::Id(RT_VERSION)).or_default();
    versions.clear();
    versions.insert(Key::Id(1), one(r.version.clone()));
    set_manifest(tree, &r.manifest);
}

/// Replaces the manifest of `tree` with `manifest`; the other resources stay.
pub fn set_manifest(tree: &mut Tree, manifest: &str) {
    let manifests = tree.entry(Key::Id(RT_MANIFEST)).or_default();
    manifests.clear();
    manifests.insert(
        Key::Id(1),
        [(
            Key::Id(LANGUAGE),
            Leaf {
                data: manifest.as_bytes().to_vec(),
                codepage: 0,
            },
        )]
        .into_iter()
        .collect(),
    );
}

/// A block of the version information: its length, the length of its value (`value_len`, in
/// words for text), its type (1 for text), its key, then its value and its children, each
/// aligned to 4 bytes. The length leaves out the padding after the last child. `None` when the
/// block is longer than its length can say (64 KiB).
fn block(
    key: &str,
    value: &[u8],
    value_len: u16,
    text: bool,
    children: &[Vec<u8>],
) -> Option<Vec<u8>> {
    let mut b = vec![0u8; 4];
    b.extend_from_slice(&u16::from(text).to_le_bytes());
    for u in key.encode_utf16().chain([0]) {
        b.extend_from_slice(&u.to_le_bytes());
    }
    b.resize(b.len().next_multiple_of(4), 0);
    b.extend_from_slice(value);
    for child in children {
        b.resize(b.len().next_multiple_of(4), 0);
        b.extend_from_slice(child);
    }
    let len = u16::try_from(b.len()).ok()?;
    b[..2].copy_from_slice(&len.to_le_bytes());
    b[2..4].copy_from_slice(&value_len.to_le_bytes());
    Some(b)
}

/// The bytes of `VS_VERSIONINFO` for `v`: the fixed part with the version as
/// `MAJOR.MINOR.PATCH.0` for the file and the product, then the strings in the table of
/// English (United States) with UTF-16 (`040904B0`), then the translation. `None` when the
/// strings make it longer than its 16-bit lengths can say.
pub fn version_info(v: &VersionInfo) -> Option<Vec<u8>> {
    let [major, minor, patch] = v.numbers.map(u32::from);
    let ms = (major << 16) | minor;
    let ls = patch << 16;
    let fixed: Vec<u8> = [
        0xFEEF_04BD, // signature
        0x0001_0000, // version of the structure
        ms,
        ls, // the file's version
        ms,
        ls,          // the product's version
        0x3F,        // the mask of the flags
        0,           // the flags
        0x0004_0004, // the system: Windows NT
        1,           // the type: an application
        0,
        0,
        0, // the subtype and the date
    ]
    .iter()
    .flat_map(|w: &u32| w.to_le_bytes())
    .collect();
    let strings: Vec<Vec<u8>> = v
        .strings
        .iter()
        .map(|(name, value)| {
            let units: Vec<u8> = value
                .encode_utf16()
                .chain([0])
                .flat_map(u16::to_le_bytes)
                .collect();
            let words = u16::try_from(units.len() / 2).ok()?;
            block(name, &units, words, true, &[])
        })
        .collect::<Option<_>>()?;
    let table = block("040904B0", &[], 0, true, &strings)?;
    let string_info = block("StringFileInfo", &[], 0, true, &[table])?;
    let translation = block("Translation", &[0x09, 0x04, 0xB0, 0x04], 4, false, &[])?;
    let var_info = block("VarFileInfo", &[], 0, true, &[translation])?;
    block(
        "VS_VERSION_INFO",
        &fixed,
        fixed.len() as u16,
        false,
        &[string_info, var_info],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resource_options() -> ResourceOptions<'static> {
        ResourceOptions {
            package_name: None,
            description: None,
            version: None,
            program_name: "app",
            file_name: "app.exe",
            product_name: None,
            company: None,
            copyright: None,
            dpi_aware: None,
            require_admin: None,
            icon: None,
        }
    }

    fn utf16(s: &str) -> Vec<u8> {
        s.encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect()
    }

    fn version_string<'a>(bytes: &'a [u8], key: &str) -> Option<&'a [u8]> {
        let key = utf16(key);
        let offset = bytes.windows(key.len()).position(|window| window == key)?;
        let value = &bytes[(offset + key.len()).next_multiple_of(4)..];
        let end = value
            .as_chunks::<2>()
            .0
            .iter()
            .position(|unit| *unit == [0, 0])?;
        Some(&value[..(end + 1) * 2])
    }

    // Missing Windows settings use the documented manifest and version defaults.
    #[test]
    fn resources_take_the_defaults() {
        let resources = windows_resources(resource_options()).unwrap();
        assert_eq!(resources.manifest, puy_host::windows_manifest(true, false));
        // The four version words in VS_FIXEDFILEINFO are zero.
        assert_eq!(&resources.version[48..64], &[0; 16]);
        for key in ["FileVersion", "ProductVersion"] {
            assert_eq!(
                version_string(&resources.version, key),
                Some(&utf16("0.0.0")[..]),
                "{key}"
            );
        }
    }

    // A product name comes from the explicit key, the package, or the program in that order.
    #[test]
    fn product_name_uses_the_first_supplied_name() {
        for (product_name, package_name, expected) in [
            (Some("product"), Some("package"), "product"),
            (None, Some("package"), "package"),
            (None, None, "app"),
        ] {
            let resources = windows_resources(ResourceOptions {
                product_name,
                package_name,
                ..resource_options()
            })
            .unwrap();
            assert_eq!(
                version_string(&resources.version, "ProductName"),
                Some(&utf16(expected)[..]),
                "product_name={product_name:?}, package_name={package_name:?}"
            );
        }
    }

    // Explicit empty strings are omitted, including an empty product name that overrides a package.
    #[test]
    fn resources_omit_empty_strings() {
        let resources = windows_resources(ResourceOptions {
            product_name: Some(""),
            package_name: Some("package"),
            company: Some(""),
            ..resource_options()
        })
        .unwrap();
        assert_eq!(version_string(&resources.version, "ProductName"), None);
        assert_eq!(version_string(&resources.version, "CompanyName"), None);
    }

    // A package version part over 65535 fails before the version resource is written.
    #[test]
    fn version_part_over_u16_is_out_of_range() {
        let resources = windows_resources(ResourceOptions {
            version: Some(Version {
                numbers: [1, 65536, 0],
                text: "1.65536.0",
            }),
            ..resource_options()
        });
        assert_eq!(resources.err(), Some(ResourceError::VersionOutOfRange));
    }

    // Oversized version strings use a separate error from out-of-range version numbers.
    #[test]
    fn oversized_version_strings_report_version_info_too_long() {
        let description = "x".repeat(33_000);
        let resources = windows_resources(ResourceOptions {
            description: Some(&description),
            ..resource_options()
        });
        assert_eq!(resources.err(), Some(ResourceError::VersionInfoTooLong));
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut b = PNG_SIGNATURE.to_vec();
        b.extend_from_slice(&13u32.to_be_bytes());
        b.extend_from_slice(b"IHDR");
        b.extend_from_slice(&width.to_be_bytes());
        b.extend_from_slice(&height.to_be_bytes());
        b.extend_from_slice(&[8, 6, 0, 0, 0]);
        b
    }

    // A PNG is one image of the size of its header; an ICO file gives each of its images, 0 in
    // its directory meaning 256.
    #[test]
    fn icons_read_from_png_and_ico() {
        let Ok(Icon::Png(image)) = read_icon(&png(48, 32)) else {
            panic!("a PNG")
        };
        assert_eq!((image.width, image.height, image.bit_count), (48, 32, 32));
        let mut ico = vec![0, 0, 1, 0, 2, 0];
        ico.extend_from_slice(&[16, 16, 0, 0, 1, 0, 32, 0, 3, 0, 0, 0, 38, 0, 0, 0]);
        ico.extend_from_slice(&[0, 0, 0, 0, 1, 0, 32, 0, 2, 0, 0, 0, 41, 0, 0, 0]);
        ico.extend_from_slice(b"abcde");
        let Ok(Icon::Ico(images)) = read_icon(&ico) else {
            panic!("an ICO file")
        };
        assert_eq!(
            images
                .iter()
                .map(|i| (i.width, i.height, i.data.as_slice()))
                .collect::<Vec<_>>(),
            [(16, 16, &b"abc"[..]), (256, 256, &b"de"[..])]
        );
        assert_eq!(
            read_icon(b"GIF89a"),
            Err("it is neither a PNG image nor an ICO file")
        );
        assert_eq!(read_icon(&ico[..30]), Err("the ICO file is cut short"));
        assert_eq!(
            read_icon(&png(1, 1)[..20]),
            Err("the PNG image is cut short")
        );
    }

    // The group of a PNG of 256×256 is one entry with 0 for the size and the image as
    // `RT_ICON` 1.
    #[test]
    fn png_icon_group() {
        let Ok(icon) = read_icon(&png(256, 256)) else {
            panic!("a PNG")
        };
        let mut tree = Tree::new();
        apply(
            &mut tree,
            &Resources {
                icon: Some(icon),
                version: Vec::new(),
                manifest: String::new(),
            },
        );
        let group = &tree[&Key::Id(RT_GROUP_ICON)][&Key::Id(1)][&Key::Id(LANGUAGE)].data;
        assert_eq!(
            group,
            &[0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 1, 0, 32, 0, 29, 0, 0, 0, 1, 0]
        );
        assert_eq!(
            tree[&Key::Id(RT_ICON)][&Key::Id(1)][&Key::Id(LANGUAGE)].data,
            png(256, 256)
        );
    }

    // The version information of `1.2.3` with one string, byte for byte.
    #[test]
    fn version_info_bytes() {
        let bytes = version_info(&VersionInfo {
            numbers: [1, 2, 3],
            strings: vec![("FileVersion", "1.2.3".to_string())],
        })
        .expect("short strings");
        let mut expected = Vec::new();
        // VS_VERSION_INFO: 6 + 32 bytes of key, padding to 40, 52 bytes of value
        expected.extend_from_slice(&[0, 0, 52, 0, 0, 0]);
        expected.extend(utf16("VS_VERSION_INFO"));
        expected.extend_from_slice(&[0, 0]);
        for w in [
            0xFEEF_04BDu32,
            0x0001_0000,
            0x0001_0002,
            0x0003_0000,
            0x0001_0002,
            0x0003_0000,
            0x3F,
            0,
            0x0004_0004,
            1,
            0,
            0,
            0,
        ] {
            expected.extend_from_slice(&w.to_le_bytes());
        }
        // StringFileInfo at 92
        let string_info_at = expected.len();
        expected.extend_from_slice(&[0, 0, 0, 0, 1, 0]);
        expected.extend(utf16("StringFileInfo"));
        // The table at 92 + 36
        let table_at = expected.len();
        expected.extend_from_slice(&[0, 0, 0, 0, 1, 0]);
        expected.extend(utf16("040904B0"));
        // The string: 6 + 24 bytes of key, padding to 32, 12 bytes of value
        let string_at = expected.len();
        expected.extend_from_slice(&[44, 0, 6, 0, 1, 0]);
        expected.extend(utf16("FileVersion"));
        expected.extend_from_slice(&[0, 0]);
        expected.extend(utf16("1.2.3"));
        assert_eq!(expected.len() - string_at, 44);
        let end = expected.len();
        let table_len = (end - table_at) as u16;
        expected[table_at..table_at + 2].copy_from_slice(&table_len.to_le_bytes());
        let info_len = (end - string_info_at) as u16;
        expected[string_info_at..string_info_at + 2].copy_from_slice(&info_len.to_le_bytes());
        // VarFileInfo, aligned
        expected.resize(expected.len().next_multiple_of(4), 0);
        let var_at = expected.len();
        expected.extend_from_slice(&[0, 0, 0, 0, 1, 0]);
        expected.extend(utf16("VarFileInfo"));
        expected.extend_from_slice(&[0, 0]);
        let translation_at = expected.len();
        expected.extend_from_slice(&[0, 0, 4, 0, 0, 0]);
        expected.extend(utf16("Translation"));
        expected.extend_from_slice(&[0, 0]);
        expected.extend_from_slice(&[0x09, 0x04, 0xB0, 0x04]);
        let end = expected.len();
        let t_len = (end - translation_at) as u16;
        expected[translation_at..translation_at + 2].copy_from_slice(&t_len.to_le_bytes());
        let v_len = (end - var_at) as u16;
        expected[var_at..var_at + 2].copy_from_slice(&v_len.to_le_bytes());
        let total = end as u16;
        expected[..2].copy_from_slice(&total.to_le_bytes());
        assert_eq!(bytes, expected);
    }

    // Strings longer than the 16-bit lengths of the blocks can say make no version information
    // (an error of the build, not a panic).
    #[test]
    fn version_info_too_long() {
        let long = |n: usize| VersionInfo {
            numbers: [1, 0, 0],
            strings: vec![("LegalCopyright", "c".repeat(n))],
        };
        assert!(version_info(&long(30_000)).is_some());
        // 33 000 UTF-16 units: 66 000 bytes in one string
        assert_eq!(version_info(&long(33_000)), None);
        // Two strings that fit alone but not together
        let two = VersionInfo {
            numbers: [1, 0, 0],
            strings: vec![
                ("CompanyName", "c".repeat(20_000)),
                ("LegalCopyright", "c".repeat(20_000)),
            ],
        };
        assert_eq!(version_info(&two), None);
    }
}
