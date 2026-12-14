//! Real-image checks (docs/sources.md "Unverified (summary)").
//!
//! Every test here is an `#[ignore]` stub: the row named in its reason is not built (ROADMAP.md).
//! Fill a stub in when its row is built; never delete it.

mod realsample;

use wimkit::metadata::Metadata;
use wimkit::security::SecurityBlock;
use wimkit::xml::Xml;
use wimkit::{Compression, Header};

#[test]
fn derived_layouts_match_a_real_image() {
    let Some(file) = realsample::file() else {
        return;
    };
    let h = Header::parse(&file).unwrap();
    assert_eq!(&file[..8], b"MSWIM\0\0\0");
    assert_eq!(h.version, 0x0001_0d00);
    assert_eq!(h.flags.bits(), 0x0002_0082);
    assert_eq!(h.compression, Compression::Xpress);
    assert_eq!(
        (h.part_number, h.total_parts, h.image_count, h.boot_index),
        (1, 1, 1, 1)
    );
    assert_eq!(h.integrity.size(), 0);

    // the security block of the one image: total length includes head, table and descriptors
    let meta = realsample::metadata(&file);
    let security = SecurityBlock::parse(&meta).unwrap();
    assert_eq!(security.total_length(), 460);
    assert_eq!(security.num_entries(), 2);
    let lengths: Vec<usize> = security.descriptors().map(|d| d.unwrap().len()).collect();
    assert_eq!(lengths, [252, 184]);
    assert_eq!(security.root_offset(), Some(464));

    // the XML and the tree agree on the file count
    let xml_bytes = h.xml_data.uncompressed_bytes(&file).unwrap();
    let xml = Xml::new(xml_bytes, 1 << 20).unwrap();
    let image = xml.images().next().unwrap().unwrap();
    assert!(image.name().unwrap().eq_ascii("DrtmAuthTxt"));
    assert_eq!(image.file_count(), Ok(Some(53)));
    let tree = Metadata::parse(&meta).unwrap();
    let files = tree
        .walk()
        .map(Result::unwrap)
        .filter(|w| w.depth > 0 && w.entry.subdir_offset() == 0)
        .count();
    assert_eq!(files, 53);
}
