//! The binary half of cell storage ([MS-FSSHTTPB]): just enough to send a
//! whole file as one PutChanges request and to read the errors in a reply.
//!
//! A file goes up as a tree of data elements: a storage index pointing at a
//! storage manifest, a cell manifest, a revision manifest and object groups
//! holding the file's chunks ([MS-FSSHTTPD] root node, one intermediate node
//! and one data node per chunk). The layout follows Microsoft's own test
//! suite (OfficeDev/Interop-TestSuites, FileSyncandWOPI), with one change
//! found against SharePoint Online: the PutChanges "content version
//! coherency check" must be an empty binary item (the suite's one zero byte
//! is refused with `InvalidSerialization`).

use ring::digest::{SHA1_FOR_LEGACY_USE_ONLY, digest};

/// A 16-byte GUID in .NET `Guid.ToByteArray` order (the first three groups
/// little-endian), which is how FSSHTTPB writes them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Guid(pub [u8; 16]);

impl Guid {
    /// Parses `8-4-4-4-12` hex (braces allowed).
    pub fn parse(s: &str) -> Option<Guid> {
        let hex: String = s.chars().filter(|c| c.is_ascii_hexdigit()).collect();
        if hex.len() != 32 {
            return None;
        }
        let mut b = [0u8; 16];
        for (i, byte) in b.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
        }
        Some(Guid([
            b[3], b[2], b[1], b[0], b[5], b[4], b[7], b[6], b[8], b[9], b[10], b[11], b[12], b[13],
            b[14], b[15],
        ]))
    }

    /// A random (version 4) GUID.
    pub fn random() -> Guid {
        let mut b = [0u8; 16];
        ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut b)
            .expect("system random source");
        b[7] = (b[7] & 0x0f) | 0x40;
        b[8] = (b[8] & 0x3f) | 0x80;
        Guid(b)
    }

    /// `8-4-4-4-12` lower-case hex.
    pub fn to_string_hyphenated(self) -> String {
        let b = self.0;
        let n = [
            b[3], b[2], b[1], b[0], b[5], b[4], b[7], b[6], b[8], b[9], b[10], b[11], b[12], b[13],
            b[14], b[15],
        ];
        let h: String = n.iter().map(|x| format!("{x:02x}")).collect();
        format!(
            "{}-{}-{}-{}-{}",
            &h[0..8],
            &h[8..12],
            &h[12..16],
            &h[16..20],
            &h[20..]
        )
    }
}

/// The well-known ids every file's storage uses.
const ROOT: Guid = Guid([
    0xb9, 0xfa, 0xde, 0x84, 0xa3, 0xaa, 0x0d, 0x4a, 0xa3, 0xa8, 0x52, 0x0c, 0x77, 0xac, 0x70, 0x73,
]); // 84DEFAB9-AAA3-4A0D-A3A8-520C77AC7073
const CELL2: Guid = Guid([
    0x65, 0x46, 0x2a, 0x6f, 0xc8, 0x42, 0xc7, 0x46, 0xba, 0xb4, 0xe2, 0x8f, 0xdc, 0xe1, 0xe3, 0x2b,
]); // 6F2A4665-42C8-46C7-BAB4-E28FDCE1E32B
const SCHEMA: Guid = Guid([
    0x94, 0x33, 0xb9, 0x0e, 0x1d, 0x57, 0xe9, 0x41, 0xaa, 0xd3, 0x88, 0x0d, 0x92, 0xd3, 0x19, 0x55,
]); // 0EB93394-571D-41E9-AAD3-880D92D31955
const USER_AGENT: Guid = Guid([
    0x7e, 0xb8, 0x31, 0xe7, 0x45, 0xdd, 0xaa, 0x44, 0xab, 0x80, 0x0c, 0x75, 0xfb, 0xd1, 0x53, 0x0e,
]); // E731B87E-DD45-44AA-AB80-0C75FBD1530E

/// Stream object types (MS-FSSHTTPB 2.2.1.5.1).
mod ty {
    pub const DATA_ELEMENT: u16 = 0x01;
    pub const OBJECT_GROUP_DECLARE: u16 = 0x18;
    pub const OBJECT_GROUP_DATA_ITEM: u16 = 0x16;
    pub const STORAGE_MANIFEST_ROOT: u16 = 0x07;
    pub const REVISION_MANIFEST_ROOT: u16 = 0x0A;
    pub const CELL_MANIFEST_REVISION: u16 = 0x0B;
    pub const STORAGE_MANIFEST_SCHEMA: u16 = 0x0C;
    pub const STORAGE_INDEX_REVISION: u16 = 0x0D;
    pub const STORAGE_INDEX_CELL: u16 = 0x0E;
    pub const STORAGE_INDEX_MANIFEST: u16 = 0x11;
    pub const DATA_ELEMENT_PACKAGE: u16 = 0x15;
    pub const REVISION_MANIFEST_GROUP_REF: u16 = 0x19;
    pub const REVISION_MANIFEST: u16 = 0x1A;
    pub const OBJECT_GROUP_DECLARATIONS: u16 = 0x1D;
    pub const OBJECT_GROUP_DATA: u16 = 0x1E;
    pub const INTERMEDIATE_NODE: u16 = 0x1F;
    pub const ROOT_NODE: u16 = 0x20;
    pub const SIGNATURE: u16 = 0x21;
    pub const DATA_SIZE: u16 = 0x22;
    pub const REQUEST: u16 = 0x40;
    pub const SUB_RESPONSE: u16 = 0x41;
    pub const SUB_REQUEST: u16 = 0x42;
    pub const RESPONSE_ERROR: u16 = 0x4D;
    pub const USER_AGENT_VERSION: u16 = 0x4F;
    pub const QUERY_CHANGES_REQUEST: u16 = 0x51;
    pub const HRESULT_ERROR: u16 = 0x52;
    pub const USER_AGENT_GUID: u16 = 0x55;
    pub const PUT_CHANGES_REQUEST: u16 = 0x5A;
    pub const QUERY_CHANGES_ARGUMENTS: u16 = 0x5B;
    pub const USER_AGENT: u16 = 0x5D;
    pub const RESPONSE: u16 = 0x62;
    pub const CELL_ERROR: u16 = 0x66;
    pub const WIN32_ERROR: u16 = 0x49;
    pub const PROTOCOL_ERROR: u16 = 0x4B;
}

/// Types whose header is followed by child objects and an end marker.
fn compound(t: u16) -> bool {
    matches!(
        t,
        0x01 | 0x10
            | 0x14
            | 0x15
            | 0x1D
            | 0x1E
            | 0x1F
            | 0x20
            | 0x29
            | 0x2D
            | 0x40
            | 0x41
            | 0x42
            | 0x43
            | 0x44
            | 0x46
            | 0x47
            | 0x4D
            | 0x5D
            | 0x62
            | 0x6B
            | 0x79
            | 0x7A
            | 0x83
            | 0x8B
    )
}

/// Compact unsigned 64-bit integer (2.2.1.1).
pub fn compact(v: u64) -> Vec<u8> {
    if v == 0 {
        return vec![0];
    }
    for (bits, n) in [
        (7u32, 1usize),
        (14, 2),
        (21, 3),
        (28, 4),
        (35, 5),
        (42, 6),
        (49, 7),
    ] {
        if v < (1u64 << bits) {
            let x = (v << n) | (1u64 << (n - 1));
            return x.to_le_bytes()[..n].to_vec();
        }
    }
    let mut out = vec![128];
    out.extend_from_slice(&v.to_le_bytes());
    out
}

/// Reads a compact integer: `(value, bytes used)`.
pub fn read_compact(b: &[u8]) -> Option<(u64, usize)> {
    let first = *b.first()?;
    if first == 0 {
        return Some((0, 1));
    }
    if first == 128 {
        let v = u64::from_le_bytes(b.get(1..9)?.try_into().ok()?);
        return Some((v, 9));
    }
    let n = first.trailing_zeros() as usize + 1;
    let mut x = 0u64;
    for (i, byte) in b.get(..n)?.iter().enumerate() {
        x |= (*byte as u64) << (8 * i);
    }
    Some((x >> n, n))
}

/// An extended GUID (2.2.1.7): a GUID and a number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExGuid {
    pub value: u32,
    pub guid: Guid,
}

fn exguid(e: Option<ExGuid>) -> Vec<u8> {
    let Some(ExGuid { value, guid }) = e else {
        return vec![0];
    };
    let mut out = if value < 0x20 {
        vec![((value << 3) | 4) as u8]
    } else if value < 0x400 {
        (((value << 6) | 32) as u16).to_le_bytes().to_vec()
    } else if value < 0x20000 {
        ((value << 7) | 64).to_le_bytes()[..3].to_vec()
    } else {
        let mut v = vec![128];
        v.extend_from_slice(&value.to_le_bytes());
        v
    };
    out.extend_from_slice(&guid.0);
    out
}

fn ex(e: ExGuid) -> Vec<u8> {
    exguid(Some(e))
}

fn binary_item(b: &[u8]) -> Vec<u8> {
    let mut out = compact(b.len() as u64);
    out.extend_from_slice(b);
    out
}

/// A stream object header start (2.2.1.5.1/2). `wide` forces the 32-bit
/// form, which the request-level objects use.
fn header(t: u16, len: usize, wide: bool) -> Vec<u8> {
    let c = compound(t) as u32;
    if !wide && t <= 0x3F && len <= 127 {
        let h = (c << 2) | ((t as u32) << 3) | ((len as u32) << 9);
        return (h as u16).to_le_bytes().to_vec();
    }
    let short = len.min(32767) as u32;
    let h = 2 | (c << 2) | ((t as u32) << 3) | (short << 17);
    let mut out = h.to_le_bytes().to_vec();
    if len >= 32767 {
        out.extend(compact(len as u64));
    }
    out
}

fn end(t: u16) -> Vec<u8> {
    if t <= 0x3F {
        vec![(1 | (t << 2)) as u8]
    } else {
        (3 | (t << 2)).to_le_bytes().to_vec()
    }
}

/// A stream object: its own fields, then (for compound types) its children
/// and an end marker. The header's length counts only the own fields.
fn object(t: u16, own: &[u8], children: &[u8]) -> Vec<u8> {
    let mut out = header(t, own.len(), false);
    out.extend_from_slice(own);
    out.extend_from_slice(children);
    if compound(t) {
        out.extend(end(t));
    }
    out
}

fn cat(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

/// Hands out the numbers that go into extended GUIDs and serial numbers.
struct Ids {
    next: u32,
}

impl Ids {
    fn ex(&mut self) -> ExGuid {
        self.next += 1;
        ExGuid {
            value: self.next,
            guid: Guid::random(),
        }
    }

    fn serial(&mut self) -> Vec<u8> {
        self.next += 1;
        let mut out = vec![128];
        out.extend_from_slice(&Guid::random().0);
        out.extend_from_slice(&(self.next as u64).to_le_bytes());
        out
    }

    fn data_element(&mut self, kind: u64, data: &[u8]) -> (ExGuid, Vec<u8>) {
        let id = self.ex();
        let own = cat(&[&ex(id), &self.serial(), &compact(kind)]);
        (id, object(ty::DATA_ELEMENT, &own, data))
    }
}

/// One chunk of the file and its signature ([MS-FSSHTTPD] 2.4).
#[derive(Debug, PartialEq)]
pub struct Chunk<'a> {
    pub data: &'a [u8],
    pub signature: Vec<u8>,
}

const SUBCHUNK: usize = 1 << 20;

fn sha1(b: &[u8]) -> Vec<u8> {
    digest(&SHA1_FOR_LEGACY_USE_ONLY, b).as_ref().to_vec()
}

/// Splits a file into chunks: ZIP packages (Office files) per entry, as
/// [MS-FSSHTTPD] 2.4.1 describes, anything else in 1 MB pieces.
pub fn chunks(file: &[u8]) -> Vec<Chunk<'_>> {
    zip_chunks(file).unwrap_or_else(|| simple_chunks(file))
}

fn simple_chunks(file: &[u8]) -> Vec<Chunk<'_>> {
    if file.is_empty() {
        return vec![Chunk {
            data: file,
            signature: sha1(file),
        }];
    }
    file.chunks(SUBCHUNK)
        .map(|c| Chunk {
            data: c,
            signature: sha1(c),
        })
        .collect()
}

fn zip_chunks(file: &[u8]) -> Option<Vec<Chunk<'_>>> {
    const LOCAL: u32 = 0x0403_4b50;
    let u16_at = |i: usize| -> Option<usize> {
        Some(u16::from_le_bytes(file.get(i..i + 2)?.try_into().ok()?) as usize)
    };
    let u32_at = |i: usize| -> Option<u32> {
        Some(u32::from_le_bytes(file.get(i..i + 4)?.try_into().ok()?))
    };
    if u32_at(0)? != LOCAL {
        return None;
    }
    let mut out = Vec::new();
    let mut i = 0;
    while u32_at(i) == Some(LOCAL) {
        let flags = u16_at(i + 6)?;
        if flags & 8 != 0 {
            // Sizes are in a data descriptor after the data, not here.
            return None;
        }
        let crc = u32_at(i + 14)?;
        let csize = u32_at(i + 18)? as usize;
        let usize_ = u32_at(i + 22)?;
        let header_len = 30 + u16_at(i + 26)? + u16_at(i + 28)?;
        let header = file.get(i..i + header_len)?;
        let data = file.get(i + header_len..i + header_len + csize)?;
        let mut data_sig = Vec::with_capacity(20);
        data_sig.extend_from_slice(&crc.to_le_bytes());
        data_sig.extend_from_slice(&(csize as u64).to_le_bytes());
        data_sig.extend_from_slice(&(usize_ as u64).to_le_bytes());
        if header_len + csize <= 4096 {
            let h = sha1(header);
            let signature = h.iter().zip(&data_sig).map(|(a, b)| a ^ b).collect();
            out.push(Chunk {
                data: &file[i..i + header_len + csize],
                signature,
            });
        } else {
            out.push(Chunk {
                data: header,
                signature: sha1(header),
            });
            if data.len() <= SUBCHUNK {
                out.push(Chunk {
                    data,
                    signature: data_sig,
                });
            } else {
                out.extend(data.chunks(SUBCHUNK).map(|c| Chunk {
                    data: c,
                    signature: sha1(c),
                }));
            }
        }
        i += header_len + csize;
    }
    // The central directory and anything after the last entry.
    out.extend(file[i..].chunks(SUBCHUNK).map(|c| Chunk {
        data: c,
        signature: sha1(c),
    }));
    Some(out)
}

/// The data elements for a whole file and the storage index that roots
/// them.
pub struct Elements {
    pub bytes: Vec<u8>,
    pub storage_index: ExGuid,
}

/// Builds the data elements that describe `file` as a new revision.
pub fn build_elements(file: &[u8]) -> Elements {
    let mut ids = Ids { next: 0 };
    let mut bytes = Vec::new();
    let mut groups = Vec::new();

    let size = |n: usize| object(ty::DATA_SIZE, &(n as u64).to_le_bytes(), &[]);
    let signature = |s: &[u8]| object(ty::SIGNATURE, &binary_item(s), &[]);
    let declare = |id: ExGuid, size: usize, refs: u64| {
        object(
            ty::OBJECT_GROUP_DECLARE,
            &cat(&[
                &ex(id),
                &compact(1),
                &compact(size as u64),
                &compact(refs),
                &compact(0),
            ]),
            &[],
        )
    };
    let data_item = |refs: &[ExGuid], data: &[u8]| {
        let mut own = compact(refs.len() as u64);
        for r in refs {
            own.extend(ex(*r));
        }
        own.extend(compact(0)); // no cell references
        own.extend(binary_item(data));
        object(ty::OBJECT_GROUP_DATA_ITEM, &own, &[])
    };
    let group = |decls: &[u8], datas: &[u8]| {
        cat(&[
            &object(ty::OBJECT_GROUP_DECLARATIONS, &[], decls),
            &object(ty::OBJECT_GROUP_DATA, &[], datas),
        ])
    };

    let leaves: Vec<(ExGuid, ExGuid, Chunk)> = chunks(file)
        .into_iter()
        .map(|c| (ids.ex(), ids.ex(), c))
        .collect();
    let root = ids.ex();
    let root_node = object(
        ty::ROOT_NODE,
        &[],
        &cat(&[&signature(&[]), &size(file.len())]),
    );
    let refs: Vec<ExGuid> = leaves.iter().map(|l| l.0).collect();
    let (id, el) = ids.data_element(
        5,
        &group(&declare(root, file.len(), 0), &data_item(&refs, &root_node)),
    );
    bytes.extend(el);
    groups.push(id);
    for (leaf, data_node, chunk) in &leaves {
        let node = object(
            ty::INTERMEDIATE_NODE,
            &[],
            &cat(&[&signature(&chunk.signature), &size(chunk.data.len())]),
        );
        let decls = cat(&[
            &declare(*leaf, chunk.data.len(), 0),
            &declare(*data_node, chunk.data.len(), 1),
        ]);
        let datas = cat(&[
            &data_item(&[*data_node], &node),
            &data_item(&[], chunk.data),
        ]);
        let (id, el) = ids.data_element(5, &group(&decls, &datas));
        bytes.extend(el);
        groups.push(id);
    }

    let revision = ExGuid {
        value: 1,
        guid: Guid::random(),
    };
    let root_id = ExGuid {
        value: 2,
        guid: ROOT,
    };
    let mut manifest = cat(&[
        &object(
            ty::REVISION_MANIFEST,
            &cat(&[&ex(revision), &exguid(None)]),
            &[],
        ),
        &object(
            ty::REVISION_MANIFEST_ROOT,
            &cat(&[&ex(root_id), &ex(root)]),
            &[],
        ),
    ]);
    for g in &groups {
        manifest.extend(object(ty::REVISION_MANIFEST_GROUP_REF, &ex(*g), &[]));
    }
    let (rev_el, el) = ids.data_element(4, &manifest);
    bytes.extend(el);
    let (cell_el, el) =
        ids.data_element(3, &object(ty::CELL_MANIFEST_REVISION, &ex(revision), &[]));
    bytes.extend(el);
    let cell_id = cat(&[
        &ex(ExGuid {
            value: 1,
            guid: ROOT,
        }),
        &ex(ExGuid {
            value: 1,
            guid: CELL2,
        }),
    ]);
    let (man_el, el) = ids.data_element(
        2,
        &cat(&[
            &object(ty::STORAGE_MANIFEST_SCHEMA, &SCHEMA.0, &[]),
            &object(
                ty::STORAGE_MANIFEST_ROOT,
                &cat(&[&ex(root_id), &cell_id]),
                &[],
            ),
        ]),
    );
    bytes.extend(el);
    let s1 = ids.serial();
    let s2 = ids.serial();
    let s3 = ids.serial();
    let (index, el) = ids.data_element(
        1,
        &cat(&[
            &object(ty::STORAGE_INDEX_MANIFEST, &cat(&[&ex(man_el), &s1]), &[]),
            &object(
                ty::STORAGE_INDEX_CELL,
                &cat(&[&cell_id, &ex(cell_el), &s2]),
                &[],
            ),
            &object(
                ty::STORAGE_INDEX_REVISION,
                &cat(&[&ex(revision), &ex(rev_el), &s3]),
                &[],
            ),
        ]),
    );
    bytes.extend(el);
    Elements {
        bytes,
        storage_index: index,
    }
}

fn request(sub_requests: &[u8], elements: Option<&[u8]>) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&12u16.to_le_bytes()); // protocol version
    out.extend_from_slice(&11u16.to_le_bytes()); // minimum version
    out.extend_from_slice(&0x9B06_9439_F329_CF9Cu64.to_le_bytes());
    out.extend(header(ty::REQUEST, 0, true));
    out.extend(header(ty::USER_AGENT, 0, true));
    out.extend(header(ty::USER_AGENT_GUID, 16, true));
    out.extend_from_slice(&USER_AGENT.0);
    out.extend(header(ty::USER_AGENT_VERSION, 4, true));
    out.extend_from_slice(&0x0FA1_2994u32.to_le_bytes());
    out.extend(end(ty::USER_AGENT));
    out.extend_from_slice(sub_requests);
    if let Some(el) = elements {
        out.extend(header(ty::DATA_ELEMENT_PACKAGE, 1, false));
        out.push(0);
        out.extend_from_slice(el);
        out.extend(end(ty::DATA_ELEMENT_PACKAGE));
    }
    out.extend(end(ty::REQUEST));
    out
}

fn sub_request(kind: u64, body: &[u8]) -> Vec<u8> {
    let own = cat(&[&compact(1), &compact(kind), &compact(0)]);
    let mut out = header(ty::SUB_REQUEST, own.len(), true);
    out.extend(own);
    out.extend_from_slice(body);
    out.extend(end(ty::SUB_REQUEST));
    out
}

/// A PutChanges request that makes `file` the file's new content.
pub fn put_changes(file: &[u8]) -> Vec<u8> {
    let elements = build_elements(file);
    let own = cat(&[
        &ex(elements.storage_index),
        &exguid(None), // no expected storage index
        // Favor coherency failure over not found; return complete knowledge.
        &[0x48],
        &binary_item(&[]), // coherency check: must be empty
        &compact(0),       // no author logins
        &[0],
    ]);
    let body = cat(&[&header(ty::PUT_CHANGES_REQUEST, own.len(), true), &own]);
    request(&sub_request(5, &body), Some(&elements.bytes))
}

/// A QueryChanges request for a whole cell (used for the editors table).
pub fn query_changes() -> Vec<u8> {
    let body = cat(&[
        &header(ty::QUERY_CHANGES_REQUEST, 2, true),
        // Include filtered-out data elements in the knowledge.
        &[0x08, 0],
        &header(ty::QUERY_CHANGES_ARGUMENTS, 3, true),
        // Storage manifest and cell changes, for the default cell (0, 0).
        &[0x03, 0, 0],
    ]);
    request(&sub_request(2, &body), None)
}

/// What a reply's error objects say.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ReplyErrors {
    /// HRESULT, Win32, cell and protocol error codes, outermost first.
    pub codes: Vec<(&'static str, u32)>,
}

impl ReplyErrors {
    pub fn is_empty(&self) -> bool {
        self.codes.is_empty()
    }
}

impl std::fmt::Display for ReplyErrors {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let parts: Vec<String> = self
            .codes
            .iter()
            .map(|(k, c)| format!("{k} 0x{c:08X}"))
            .collect();
        f.write_str(&parts.join(", "))
    }
}

/// One stream object found while walking a reply.
struct Found<'a> {
    kind: u16,
    own: &'a [u8],
}

/// Walks the stream objects of a reply (after its 12-byte preamble).
/// Compound objects are entered; non-compound ones are skipped whole.
fn walk(b: &[u8]) -> Option<Vec<Found<'_>>> {
    let mut out = Vec::new();
    let mut i = 12usize.min(b.len());
    while i < b.len() {
        let low = b[i] & 3;
        if low == 1 {
            i += 1;
            continue;
        }
        if low == 3 {
            i += 2;
            continue;
        }
        let (kind, compound, mut len, mut hl) = if low == 0 {
            let h = u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?) as u32;
            ((h >> 3) & 0x3f, (h >> 2) & 1, (h >> 9) as usize, 2)
        } else {
            let h = u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?);
            ((h >> 3) & 0x3fff, (h >> 2) & 1, (h >> 17) as usize, 4)
        };
        if low == 2 && len == 32767 {
            let (v, n) = read_compact(b.get(i + 4..)?)?;
            len = v as usize;
            hl += n;
        }
        let own = b.get(i + hl..i + hl + len)?;
        out.push(Found {
            kind: kind as u16,
            own,
        });
        let _ = compound;
        i += hl + len;
    }
    Some(out)
}

/// The error codes in a reply; empty when it reports none.
pub fn reply_errors(b: &[u8]) -> Result<ReplyErrors, String> {
    let objects = walk(b).ok_or("the cell storage reply is cut short")?;
    if !objects.iter().any(|o| o.kind == ty::RESPONSE) {
        return Err("the cell storage reply has no response object".into());
    }
    let mut errors = ReplyErrors::default();
    for o in &objects {
        let code = || {
            o.own
                .get(..4)
                .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
        };
        let name = match o.kind {
            ty::HRESULT_ERROR => "HRESULT",
            ty::WIN32_ERROR => "Win32",
            ty::CELL_ERROR => "cell error",
            ty::PROTOCOL_ERROR => "protocol error",
            _ => continue,
        };
        if let Some(c) = code() {
            // The access checks in a reply carry HRESULT 0 for "allowed".
            if c != 0 {
                errors.codes.push((name, c));
            }
        }
    }
    let _ = (ty::RESPONSE_ERROR, ty::SUB_RESPONSE);
    Ok(errors)
}

/// Every object-data blob in a reply's data elements (for the editors
/// table, whose XML sits in one of them).
pub fn object_data(b: &[u8]) -> Vec<Vec<u8>> {
    let Some(objects) = walk(b) else {
        return Vec::new();
    };
    objects
        .iter()
        .filter(|o| o.kind == ty::OBJECT_GROUP_DATA_ITEM)
        .filter_map(|o| {
            // Object extended GUID array, cell id array, then the data.
            let mut i = 0;
            let (n, used) = read_compact(o.own)?;
            i += used;
            for _ in 0..n {
                i += exguid_len(o.own.get(i..)?)?;
            }
            let (cells, used) = read_compact(o.own.get(i..)?)?;
            i += used;
            for _ in 0..cells * 2 {
                i += exguid_len(o.own.get(i..)?)?;
            }
            let (len, used) = read_compact(o.own.get(i..)?)?;
            i += used;
            Some(o.own.get(i..i + len as usize)?.to_vec())
        })
        .collect()
}

fn exguid_len(b: &[u8]) -> Option<usize> {
    let first = *b.first()?;
    Some(match first {
        0 => 1,
        _ if first & 7 == 4 => 17,
        _ if first & 63 == 32 => 18,
        _ if first & 127 == 64 => 19,
        128 => 21,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_round_trips() {
        for v in [0u64, 1, 127, 128, 16383, 16384, 300_000, 1 << 40, u64::MAX] {
            let b = compact(v);
            assert_eq!(read_compact(&b), Some((v, b.len())), "{v}");
        }
        assert_eq!(compact(5), vec![0x0b]);
        assert_eq!(compact(200), vec![0x22, 0x03]);
    }

    #[test]
    fn guids_use_dotnet_order() {
        let g = Guid::parse("84DEFAB9-AAA3-4A0D-A3A8-520C77AC7073").unwrap();
        assert_eq!(g, ROOT);
        assert_eq!(
            g.to_string_hyphenated(),
            "84defab9-aaa3-4a0d-a3a8-520c77ac7073"
        );
        assert_eq!(
            exguid(Some(ExGuid { value: 1, guid: g }))[..2],
            [0x0c, 0xb9]
        );
        assert_eq!(
            Guid::parse("{29358EC1-E813-4793-8E70-ED0344E7B73C}")
                .unwrap()
                .0[0],
            0xc1
        );
    }

    #[test]
    fn headers_pack_bits_low_first() {
        // 16-bit: type 0x11, length 5, not compound.
        assert_eq!(
            header(0x11, 5, false),
            ((0x11u16 << 3) | (5 << 9)).to_le_bytes()
        );
        // Compound data element.
        assert_eq!(header(0x01, 0, false)[0] & 4, 4);
        // 32-bit with a large length.
        let h = header(0x16, 40_000, false);
        assert_eq!(h.len(), 4 + compact(40_000).len());
        assert_eq!(end(0x15), vec![0x55]);
        assert_eq!(end(0x40), (3u16 | (0x40 << 2)).to_le_bytes().to_vec());
    }

    /// The bytes of a QueryAccess request that SharePoint Online accepted.
    #[test]
    fn request_frame_matches_the_accepted_one() {
        let accepted = "0c000b009ccf29f33994069b06020000ee020000aa0220007eb831e745ddaa44ab800c75fbd1530e7a0208009429a10f7701160206000303000b010301";
        let mine: String = request(&sub_request(1, &[]), None)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(mine, accepted);
    }

    #[test]
    fn put_changes_has_an_empty_coherency_check() {
        let r = put_changes(b"hello");
        let found = walk(&r).unwrap();
        let put = found
            .iter()
            .find(|o| o.kind == ty::PUT_CHANGES_REQUEST)
            .unwrap();
        // storage index (17) + null expected (1) + flags (1) + empty item (1) + logins (1) + reserved (1)
        assert_eq!(put.own.len(), 22);
        assert_eq!(&put.own[17..], &[0x00, 0x48, 0x00, 0x00, 0x00]);
    }

    fn tiny_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        // Stored (method 0) entries with sizes in the local headers.
        let mut out = Vec::new();
        for (name, data) in entries {
            out.extend(0x0403_4b50u32.to_le_bytes());
            out.extend([20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            out.extend(0x1234_5678u32.to_le_bytes());
            out.extend((data.len() as u32).to_le_bytes());
            out.extend((data.len() as u32).to_le_bytes());
            out.extend((name.len() as u16).to_le_bytes());
            out.extend(0u16.to_le_bytes());
            out.extend(name.as_bytes());
            out.extend(*data);
        }
        out.extend(0x0605_4b50u32.to_le_bytes());
        out.extend([0u8; 18]);
        out
    }

    #[test]
    fn zip_files_chunk_per_entry() {
        let big = vec![7u8; 5000];
        let z = tiny_zip(&[("a.xml", b"<a/>"), ("big.bin", &big)]);
        let c = chunks(&z);
        // small entry whole, big entry as header + data, then the tail.
        assert_eq!(c.len(), 4);
        assert_eq!(c[0].data.len(), 30 + 5 + 4);
        assert_eq!(c[1].data.len(), 30 + 7);
        assert_eq!(c[2].data, &big[..]);
        assert_eq!(c[2].signature.len(), 20);
        assert_eq!(c[3].data.len(), 22);
        let joined: Vec<u8> = c.iter().flat_map(|c| c.data.to_vec()).collect();
        assert_eq!(joined, z);
    }

    #[test]
    fn other_files_chunk_by_megabyte() {
        let data = vec![1u8; SUBCHUNK * 2 + 10];
        let c = chunks(&data);
        assert_eq!(c.len(), 3);
        assert_eq!(c[2].data.len(), 10);
        assert_eq!(chunks(b"").len(), 1);
    }

    /// Recorded replies (SharePoint Online, 2026-12-30).
    #[test]
    fn reads_reply_errors() {
        let ok = hex(
            "0d000b009dcf29f33994069b1603020000ac0200550e0206000303001e0200006e022000f2c8548401e45a40a198a10b6991b56e920208000000000037010f01360200006e022000f2c8548401e45a40a198a10b6991b56e920208000000000037011b01260500006e022000f2c8548401e45a40a198a10b6991b56e92020800050007806e022000f2c8548401e45a40a198a10b6991b56e920208000500078037013701930207018b01",
        );
        // QueryAccess: read/write allowed (HRESULT 0), a newer access kind
        // denied; the walk reports the non-zero codes only.
        let e = reply_errors(&ok).unwrap();
        assert_eq!(
            e.codes,
            vec![("HRESULT", 0x8007_0005), ("HRESULT", 0x8007_0005)]
        );
        let locked = base64::Engine::decode(
            &base64::engine::general_purpose::STANDARD,
            "DQALAJ3PKfM5lAabFgMCAACsAgBVDgIGAAMLAW4CIADyyFSEAeRaQKGYoQtpkbVukgIIAHkXB4BuAiAA8shUhAHkWkChmKELaZG1bpICCAByFweANwE3AQcBiwE=",
        )
        .unwrap();
        let e = reply_errors(&locked).unwrap();
        assert_eq!(e.codes[0], ("HRESULT", 0x8007_1779));
        assert!(reply_errors(b"short").is_err());
    }

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }
}
