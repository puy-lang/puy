//! The resources of a Windows executable (the section `.rsrc`; `docs/spec/build.md` 3.3): read
//! into a tree of three levels (type, name, language) and written again at another place. The
//! form is that of the published PE format: tables of 16 bytes with entries of 8 (the names
//! before the numbers, each in ascending order), strings with their length in UTF-16 units,
//! entries of data of 16 bytes with the RVA of the data.

use std::collections::BTreeMap;

use crate::runtime::payload::pe::u32_at;

/// The name of a type, a resource or a language: a string (UTF-16) or a number. The strings
/// come first, as the tables put them.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Key {
    Name(Vec<u16>),
    Id(u16),
}

/// A resource: its bytes and its code page (0 for those `puy build` makes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leaf {
    pub data: Vec<u8>,
    pub codepage: u32,
}

/// The resources by type, name and language.
pub type Tree = BTreeMap<Key, BTreeMap<Key, BTreeMap<Key, Leaf>>>;

/// The types `puy build` replaces (`docs/spec/build.md` 3.3).
pub const RT_ICON: u16 = 3;
pub const RT_GROUP_ICON: u16 = 14;
pub const RT_VERSION: u16 = 16;
pub const RT_MANIFEST: u16 = 24;

/// The high bit of an entry: a name (in its first word) or a table (in its second).
const HIGH: u32 = 0x8000_0000;

/// Why the resources cannot be read.
const BROKEN: &str = "its resources cannot be read";

/// What an entry of a table points at, as an offset from the root table.
enum Child {
    Table(u32),
    Data(u32),
}

/// The bytes of the image at an RVA, `None` outside the image.
type At<'a> = dyn Fn(u32, usize) -> Option<&'a [u8]> + 'a;

/// Reads the tree whose root table is at the RVA `root`.
pub fn parse<'a>(root: u32, at: &At<'a>) -> Result<Tree, &'static str> {
    let table_at = |child: Child| match child {
        Child::Table(off) => Ok(off),
        Child::Data(_) => Err(BROKEN),
    };
    let mut tree = Tree::new();
    for (ty, child) in table(root, 0, at)? {
        let names = tree.entry(ty).or_default();
        for (name, child) in table(root, table_at(child)?, at)? {
            let langs = names.entry(name).or_default();
            for (lang, child) in table(root, table_at(child)?, at)? {
                // The third level points at entries of data
                let Child::Data(entry) = child else {
                    return Err(BROKEN);
                };
                let e = at(root.checked_add(entry).ok_or(BROKEN)?, 16).ok_or(BROKEN)?;
                let word = |o: usize| u32_at(e, o).ok_or(BROKEN);
                let (rva, size, codepage) = (word(0)?, word(4)?, word(8)?);
                let data = at(rva, size as usize).ok_or(BROKEN)?.to_vec();
                langs.insert(lang, Leaf { data, codepage });
            }
        }
    }
    Ok(tree)
}

/// The entries of the table at the offset `off` from the root at the RVA `root`.
fn table<'a>(root: u32, off: u32, at: &At<'a>) -> Result<Vec<(Key, Child)>, &'static str> {
    let rva = |o: u32| root.checked_add(o).ok_or(BROKEN);
    let head = at(rva(off)?, 16).ok_or(BROKEN)?;
    let count = u16::from_le_bytes([head[12], head[13]]) as usize
        + u16::from_le_bytes([head[14], head[15]]) as usize;
    let entries = at(rva(off)?.checked_add(16).ok_or(BROKEN)?, count * 8).ok_or(BROKEN)?;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let word = |o: usize| u32_at(entries, i * 8 + o).ok_or(BROKEN);
        let (first, second) = (word(0)?, word(4)?);
        let key = if first & HIGH != 0 {
            let s = rva(first & !HIGH)?;
            let len = at(s, 2).ok_or(BROKEN)?;
            let len = u16::from_le_bytes([len[0], len[1]]) as usize;
            let units = at(s.checked_add(2).ok_or(BROKEN)?, len * 2).ok_or(BROKEN)?;
            Key::Name(
                units
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_le_bytes(*c))
                    .collect(),
            )
        } else {
            Key::Id(u16::try_from(first).map_err(|_| BROKEN)?)
        };
        let child = if second & HIGH != 0 {
            Child::Table(second & !HIGH)
        } else {
            Child::Data(second)
        };
        out.push((key, child));
    }
    Ok(out)
}

/// The bytes of the section of `tree` placed at the RVA `base`: the tables (by level), the
/// strings, the entries of data, then the data, each aligned to 8 bytes.
pub fn write(tree: &Tree, base: u32) -> Vec<u8> {
    // The tables, level by level: (keys of the entries) in the order they are written
    let level1: Vec<&Key> = tree.keys().collect();
    let level2: Vec<Vec<&Key>> = tree.values().map(|n| n.keys().collect()).collect();
    let level3: Vec<Vec<&Key>> = tree
        .values()
        .flat_map(|n| n.values().map(|l| l.keys().collect()))
        .collect();
    let table_len = |n: usize| 16 + 8 * n;
    let mut tables_len = table_len(level1.len());
    let level2_at: Vec<usize> = level2
        .iter()
        .map(|t| {
            let at = tables_len;
            tables_len += table_len(t.len());
            at
        })
        .collect();
    let level3_at: Vec<usize> = level3
        .iter()
        .map(|t| {
            let at = tables_len;
            tables_len += table_len(t.len());
            at
        })
        .collect();
    // The strings of the names, in the order of the keys of all the tables
    let mut strings: Vec<u8> = Vec::new();
    let mut string_at: BTreeMap<&[u16], usize> = BTreeMap::new();
    let all_keys = level1
        .iter()
        .chain(level2.iter().flatten())
        .chain(level3.iter().flatten());
    for k in all_keys {
        if let Key::Name(units) = k
            && !string_at.contains_key(units.as_slice())
        {
            string_at.insert(units, tables_len + strings.len());
            strings.extend_from_slice(&(units.len() as u16).to_le_bytes());
            for u in units {
                strings.extend_from_slice(&u.to_le_bytes());
            }
        }
    }
    let leaves: Vec<&Leaf> = tree
        .values()
        .flat_map(|n| n.values().flat_map(|l| l.values()))
        .collect();
    let entries_at = (tables_len + strings.len()).next_multiple_of(8);
    let mut data_at = entries_at + 16 * leaves.len();
    let leaf_at: Vec<usize> = leaves
        .iter()
        .map(|l| {
            data_at = data_at.next_multiple_of(8);
            let at = data_at;
            data_at += l.data.len();
            at
        })
        .collect();

    let mut out = Vec::with_capacity(data_at);
    let key_word = |k: &Key| match k {
        Key::Name(units) => HIGH | string_at[units.as_slice()] as u32,
        Key::Id(id) => u32::from(*id),
    };
    let header = |out: &mut Vec<u8>, keys: &[&Key]| {
        let names = keys.iter().filter(|k| matches!(k, Key::Name(_))).count();
        out.extend_from_slice(&[0; 12]);
        out.extend_from_slice(&(names as u16).to_le_bytes());
        out.extend_from_slice(&((keys.len() - names) as u16).to_le_bytes());
    };
    let entry = |out: &mut Vec<u8>, k: &Key, second: u32| {
        out.extend_from_slice(&key_word(k).to_le_bytes());
        out.extend_from_slice(&second.to_le_bytes());
    };
    header(&mut out, &level1);
    for (k, at) in level1.iter().zip(&level2_at) {
        entry(&mut out, k, HIGH | *at as u32);
    }
    let mut next3 = level3_at.iter();
    for keys in &level2 {
        header(&mut out, keys);
        for k in keys {
            let at = next3.next().expect("a table for each name");
            entry(&mut out, k, HIGH | *at as u32);
        }
    }
    let mut next_leaf = 0;
    for keys in &level3 {
        header(&mut out, keys);
        for k in keys {
            entry(&mut out, k, (entries_at + 16 * next_leaf) as u32);
            next_leaf += 1;
        }
    }
    out.extend_from_slice(&strings);
    out.resize(entries_at, 0);
    for (l, at) in leaves.iter().zip(&leaf_at) {
        out.extend_from_slice(&(base + *at as u32).to_le_bytes());
        out.extend_from_slice(&(l.data.len() as u32).to_le_bytes());
        out.extend_from_slice(&l.codepage.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
    }
    for (l, at) in leaves.iter().zip(&leaf_at) {
        out.resize(*at, 0);
        out.extend_from_slice(&l.data);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(s: &str) -> Key {
        Key::Name(s.encode_utf16().collect())
    }

    fn leaf(data: &[u8]) -> Leaf {
        Leaf {
            data: data.to_vec(),
            codepage: 0,
        }
    }

    // A tree with named and numbered keys is read back the same from the bytes written at an
    // RVA (the entries of data hold RVAs, the rest offsets from the root).
    #[test]
    fn tree_round_trips() {
        let mut tree = Tree::new();
        tree.entry(Key::Id(RT_MANIFEST))
            .or_default()
            .entry(Key::Id(1))
            .or_default()
            .insert(Key::Id(0x409), leaf(b"<assembly/>"));
        let custom = tree.entry(name("DATA")).or_default();
        custom
            .entry(name("ONE"))
            .or_default()
            .insert(Key::Id(0), leaf(b"1"));
        custom
            .entry(Key::Id(7))
            .or_default()
            .insert(Key::Id(0x411), leaf(b"seven"));
        let base = 0x5000;
        let bytes = write(&tree, base);
        let at = |rva: u32, len: usize| {
            let start = rva.checked_sub(base)? as usize;
            bytes.get(start..start + len)
        };
        assert_eq!(parse(base, &at).unwrap(), tree);
    }

    // The layout of one resource: the three tables, the entry of data with the RVA, then the
    // data aligned to 8 bytes.
    #[test]
    fn one_resource_layout() {
        let mut tree = Tree::new();
        tree.entry(Key::Id(RT_MANIFEST))
            .or_default()
            .entry(Key::Id(1))
            .or_default()
            .insert(Key::Id(0x409), leaf(b"xyz"));
        let bytes = write(&tree, 0x1000);
        let words: Vec<u32> = bytes[..88]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| u32::from_le_bytes(*c))
            .collect();
        assert_eq!(
            words,
            [
                0,
                0,
                0,
                1 << 16,
                24,
                HIGH | 24, // type 24
                0,
                0,
                0,
                1 << 16,
                1,
                HIGH | 48, // name 1
                0,
                0,
                0,
                1 << 16,
                0x409,
                72, // language 0x409
                0x1000 + 88,
                3,
                0,
                0, // the entry of data
            ]
        );
        assert_eq!(&bytes[88..], b"xyz");
    }
}
