//! Encodes a temporary Git index fixture directly according to gitformat-index without running Git
//! or reading user configuration.

use gix_index::hash::{Kind, ObjectId};

pub fn checksum(bytes: &[u8], kind: Kind) -> ObjectId {
    let mut hasher = gix_index::hash::hasher(kind);
    hasher.update(bytes);
    hasher.try_finalize().unwrap()
}

pub fn index(paths: &[&str], version: u32, kind: Kind, extension: &[u8]) -> Vec<u8> {
    let mut bytes = b"DIRC".to_vec();
    bytes.extend(version.to_be_bytes());
    bytes.extend((paths.len() as u32).to_be_bytes());
    let mut previous = 0;
    for path in paths {
        let start = bytes.len();
        bytes.extend([0; 40]);
        bytes[start + 24..start + 28].copy_from_slice(&0o100644u32.to_be_bytes());
        bytes.extend(vec![0; kind.len_in_bytes()]);
        bytes.extend((path.len() as u16).to_be_bytes());
        if version == 4 {
            assert!(previous < 128);
            bytes.push(previous as u8);
        }
        bytes.extend(path.as_bytes());
        bytes.push(0);
        if version != 4 {
            while !(bytes.len() - start).is_multiple_of(8) {
                bytes.push(0);
            }
        }
        previous = path.len();
    }
    bytes.extend(extension);
    bytes.extend(checksum(&bytes, kind).as_bytes());
    bytes
}

pub fn split(shared: ObjectId, count: u32, deleted: u64, replaced: u64) -> Vec<u8> {
    let mut data = shared.as_bytes().to_vec();
    for bits in [deleted, replaced] {
        data.extend(count.to_be_bytes());
        data.extend(2u32.to_be_bytes());
        data.extend((1u64 << 33).to_be_bytes());
        data.extend(bits.to_be_bytes());
        data.extend(0u32.to_be_bytes());
    }
    let mut extension = b"link".to_vec();
    extension.extend((data.len() as u32).to_be_bytes());
    extension.extend(data);
    extension
}
