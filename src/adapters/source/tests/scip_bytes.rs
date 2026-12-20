//! Writes a SCIP index for the tests.

const VARINT: u64 = 0;
const WITH_LENGTH: u64 = 2;

pub(crate) fn varint(mut value: u64) -> Vec<u8> {
    let mut bytes = Vec::new();
    while value >= 0x80 {
        bytes.push(value as u8 | 0x80);
        value >>= 7;
    }
    bytes.push(value as u8);
    bytes
}

pub(crate) fn number(field: u64, value: u64) -> Vec<u8> {
    [varint(field << 3 | VARINT), varint(value)].concat()
}

pub(crate) fn bytes(field: u64, value: &[u8]) -> Vec<u8> {
    let key = varint(field << 3 | WITH_LENGTH);
    [key, varint(value.len() as u64), value.to_vec()].concat()
}

/// A name in line `range[0]` (from 0), from byte `range[1]` to `range[2]`.
pub(crate) fn occurrence(range: &[u64], symbol: &str, defines: bool) -> Vec<u8> {
    let range: Vec<u8> = range.iter().flat_map(|n| varint(*n)).collect();
    let mut message = bytes(1, &range);
    message.extend(bytes(2, symbol.as_bytes()));
    if defines {
        message.extend(number(3, 1));
    }
    message
}

/// What an index prints about a symbol: `let key: ClaimKey`.
pub(crate) fn signature(symbol: &str, text: &str) -> Vec<u8> {
    [
        bytes(1, symbol.as_bytes()),
        bytes(7, &bytes(5, text.as_bytes())),
    ]
    .concat()
}

pub(crate) fn document(path: &str, occurrences: &[Vec<u8>]) -> Vec<u8> {
    let occurrences = occurrences.iter().flat_map(|o| bytes(2, o));
    let path = bytes(1, path.as_bytes()).into_iter();
    path.chain(occurrences).collect()
}

pub(crate) fn index(project: &str, documents: &[Vec<u8>]) -> Vec<u8> {
    let metadata = bytes(1, &bytes(3, project.as_bytes())).into_iter();
    let documents = documents.iter().flat_map(|d| bytes(2, d));
    metadata.chain(documents).collect()
}

/// How an index names the directory it was made in.
pub(crate) fn address(dir: &std::path::Path) -> String {
    format!("file://{}", dir.display())
}
