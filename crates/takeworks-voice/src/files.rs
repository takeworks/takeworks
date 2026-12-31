//! Reads the files the voices come with: JSON, MessagePack and NumPy's own format.

use std::{collections::HashMap, fs, io::Read, path::Path};

use rmpv::Value;

use crate::{Error, Result};

/// A table of numbers with any number of dimensions.
#[derive(Clone, Debug, Default)]
pub struct Array {
    /// The size of each dimension, the outermost first.
    pub shape: Vec<usize>,
    /// The numbers, row after row.
    pub data: Vec<f32>,
}

impl Array {
    /// The length of one row of a table with two dimensions.
    pub fn width(&self) -> usize {
        self.shape.last().copied().unwrap_or(1)
    }

    /// A row, or nothing when the table is shorter.
    pub fn row(&self, index: usize) -> &[f32] {
        let width = self.width();
        self.data.get(index * width..(index + 1) * width).unwrap_or_default()
    }
}

/// An error about a file that does not hold what it should.
pub fn damaged(path: &Path, why: impl ToString) -> Error {
    Error::Damaged { path: path.to_owned(), why: why.to_string() }
}

/// The bytes of a file.
pub fn bytes(path: &Path) -> Result<Vec<u8>> {
    fs::read(path).map_err(|source| Error::File { path: path.to_owned(), source })
}

/// A JSON file.
pub fn json(path: &Path) -> Result<serde_json::Value> {
    serde_json::from_slice(&bytes(path)?).map_err(|e| damaged(path, e))
}

/// A MessagePack file.
pub fn message_pack(path: &Path) -> Result<Value> {
    rmpv::decode::read_value(&mut bytes(path)?.as_slice()).map_err(|e| damaged(path, e))
}

/// The value under a name, whether the name was written as text or as bytes.
pub fn entry<'a>(map: &'a Value, name: &str) -> Option<&'a Value> {
    map.as_map()?.iter().find(|(key, _)| key.as_slice() == Some(name.as_bytes())).map(|(_, value)| value)
}

/// A table saved inside a MessagePack file by `msgpack-numpy`.
pub fn packed_array(value: &Value) -> Option<Array> {
    if entry(value, "type")?.as_slice()? != b"<f4" {
        return None;
    }
    let shape = entry(value, "shape")?
        .as_array()?
        .iter()
        .map(|n| n.as_u64().map(|n| n as usize))
        .collect::<Option<Vec<_>>>()?;
    checked(shape, floats(entry(value, "data")?.as_slice()?))
}

/// All tables of a `.npz` file, by name.
pub fn npz(path: &Path) -> Result<HashMap<String, Array>> {
    let file = fs::File::open(path).map_err(|source| Error::File { path: path.to_owned(), source })?;
    let mut archive = zip::ZipArchive::new(std::io::BufReader::new(file)).map_err(|e| damaged(path, e))?;
    let mut tables = HashMap::new();
    for index in 0..archive.len() {
        let mut member = archive.by_index(index).map_err(|e| damaged(path, e))?;
        let mut content = Vec::new();
        member.read_to_end(&mut content).map_err(|e| damaged(path, e))?;
        let name = member.name().map_err(|e| damaged(path, e.to_string()))?.trim_end_matches(".npy").to_owned();
        let table = npy(&content).ok_or_else(|| damaged(path, format!("{name} cannot be read")))?;
        tables.insert(name, table);
    }
    Ok(tables)
}

/// One NumPy table: a short text header, then the numbers.
fn npy(content: &[u8]) -> Option<Array> {
    let rest = content.strip_prefix(b"\x93NUMPY")?;
    let (length, start) = match rest.first()? {
        1 => (u16::from_le_bytes(rest.get(2..4)?.try_into().ok()?) as usize, 4),
        _ => (u32::from_le_bytes(rest.get(2..6)?.try_into().ok()?) as usize, 6),
    };
    let header = std::str::from_utf8(rest.get(start..start + length)?).ok()?;
    if !header.contains("'<f4'") || header.contains("'fortran_order': True") {
        return None;
    }
    let shape = header.split_once("'shape': (")?.1.split_once(')')?.0;
    let shape = shape
        .split(',')
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(|n| n.parse().ok())
        .collect::<Option<Vec<usize>>>()?;
    checked(shape, floats(rest.get(start + length..)?))
}

fn checked(shape: Vec<usize>, data: Vec<f32>) -> Option<Array> {
    let count = shape.iter().try_fold(1usize, |all, n| all.checked_mul(*n))?;
    (count == data.len()).then_some(Array { shape, data })
}

/// Numbers of four bytes each, the smallest byte first.
pub fn floats(bytes: &[u8]) -> Vec<f32> {
    bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_numpy_table_is_read_and_a_wrong_one_refused() {
        let header = b"{'descr': '<f4', 'fortran_order': False, 'shape': (2, 2), }\n";
        let mut content = b"\x93NUMPY\x01\x00".to_vec();
        content.extend((header.len() as u16).to_le_bytes());
        content.extend(header);
        for n in [1.0f32, 2.0, 3.0, 4.5] {
            content.extend(n.to_le_bytes());
        }
        let table = npy(&content).unwrap();
        assert_eq!((table.shape.as_slice(), table.row(1), table.row(9).len()), (&[2, 2][..], &[3.0, 4.5][..], 0));
        assert!(npy(&content[..content.len() - 4]).is_none());
        assert!(npy(b"nothing").is_none());
    }
}
