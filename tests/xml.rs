//! The XML data (wim.xml).
//!
//! The paper's sample is encoded here as UTF-16LE with a BOM. The element set beyond the sample is from the element
//! names in [MS-WDSOSD] 4.4 (recorded in `docs/sources.md`); the text of that example is not reproduced, so the second
//! case is built from the names, not copied.

use wimkit::Error;
use wimkit::xml::{MAX_DEPTH, Xml};

const CAP: usize = 1 << 20;

/// UTF-16LE with a leading BOM.
fn utf16(s: &str) -> Vec<u8> {
    let mut out = vec![0xFF, 0xFE];
    for u in s.encode_utf16() {
        out.extend_from_slice(&u.to_le_bytes());
    }
    out
}

const PAPER: &str = "<WIM>
  <TOTALBYTES>121960277</TOTALBYTES>
  <IMAGE INDEX=\"1\">
    <DIRCOUNT>526</DIRCOUNT>
    <FILECOUNT>3030</FILECOUNT>
    <TOTALBYTES>258581030</TOTALBYTES>
    <CREATIONTIME>
      <HIGHPART>0x01C6FE73</HIGHPART>
      <LOWPART>0x4ADB2D90</LOWPART>
    </CREATIONTIME>
    <LASTMODIFICATIONTIME>
      <HIGHPART>0x01C6FE73</HIGHPART>
      <LOWPART>0x5E8DBB1E</LOWPART>
    </LASTMODIFICATIONTIME>
  </IMAGE>
</WIM>
";

fn first_image(xml: &str) -> Result<String, Error> {
    let bytes = utf16(xml);
    let doc = Xml::new(&bytes, CAP)?;
    let image = doc.images().next().expect("an image")?;
    Ok(image
        .name()
        .map(|n| n.chars().collect())
        .unwrap_or_default())
}

fn new_err(bytes: &[u8]) -> Error {
    Xml::new(bytes, CAP).expect_err("must be refused")
}

#[test]
fn paper_sample_parses() {
    let bytes = utf16(PAPER);
    let doc = Xml::new(&bytes, CAP).unwrap();
    let images: Vec<_> = doc.images().collect::<Result<_, _>>().unwrap();
    assert_eq!(images.len(), 1);
    let image = &images[0];
    assert_eq!(image.index(), 1);
    assert_eq!(image.dir_count(), Ok(Some(526)));
    assert_eq!(image.file_count(), Ok(Some(3030)));
    // the root's own TOTALBYTES must not be taken for the image's
    assert_eq!(image.total_bytes(), Ok(Some(258_581_030)));
    assert_eq!(image.creation_time(), Ok(Some(0x01C6_FE73_4ADB_2D90)));
    assert_eq!(
        image.last_modification_time(),
        Ok(Some(0x01C6_FE73_5E8D_BB1E))
    );
    assert!(image.name().is_none());
    assert!(image.description().is_none());
    assert!(image.flags().is_none());
}

#[test]
fn wdsosd_element_set_parses() {
    let xml = "<?xml version=\"1.0\"?>
<!-- a comment, skipped -->
<WIM>
  <IMAGE INDEX='2' EXTRA=\"x\">
    <WINDOWS><ARCH>9</ARCH><VERSION><MAJOR>10</MAJOR><BUILD>1</BUILD></VERSION></WINDOWS>
    <NAME>Pro &amp; Co &lt;1&gt;</NAME>
    <DESCRIPTION>The &quot;Pro&apos;s&quot; image</DESCRIPTION>
    <FLAGS>Professional</FLAGS>
    <DISPLAYNAME>shown</DISPLAYNAME>
    <FILECOUNT>7</FILECOUNT>
    <LASTMODIFICATIONTIME><LOWPART>0x00000002</LOWPART><HIGHPART>0x1</HIGHPART></LASTMODIFICATIONTIME>
  </IMAGE>
  <IMAGE INDEX=\"3\"/>
</WIM>";
    let bytes = utf16(xml);
    let doc = Xml::new(&bytes, CAP).unwrap();
    let images: Vec<_> = doc.images().collect::<Result<_, _>>().unwrap();
    assert_eq!(images.len(), 2);
    let a = &images[0];
    assert_eq!(a.index(), 2);
    assert_eq!(
        a.name().unwrap().chars().collect::<String>(),
        "Pro & Co <1>"
    );
    assert!(a.name().unwrap().eq_ascii("Pro & Co <1>"));
    assert!(!a.name().unwrap().eq_ascii("Pro"));
    assert_eq!(
        a.description().unwrap().chars().collect::<String>(),
        "The \"Pro's\" image"
    );
    assert!(a.flags().unwrap().eq_ascii("Professional"));
    assert_eq!(a.file_count(), Ok(Some(7)));
    assert_eq!(a.dir_count(), Ok(None));
    // element order inside the time is not assumed
    assert_eq!(a.last_modification_time(), Ok(Some(0x1_0000_0002)));
    assert_eq!(a.creation_time(), Ok(None));
    let b = &images[1];
    assert_eq!(b.index(), 3);
    assert!(b.name().is_none());
}

#[test]
fn image_without_name_has_none() {
    let bytes = utf16("<WIM><IMAGE INDEX=\"1\"><DIRCOUNT>1</DIRCOUNT></IMAGE></WIM>");
    let doc = Xml::new(&bytes, CAP).unwrap();
    let image = doc.images().next().unwrap().unwrap();
    assert!(image.name().is_none());
    assert_eq!(image.dir_count(), Ok(Some(1)));
}

#[test]
fn unknown_elements_and_other_roots() {
    let bytes =
        utf16("<WIM><X><IMAGE INDEX=\"9\"/></X><Y/><IMAGE INDEX=\"4\"><Z>1</Z></IMAGE></WIM>");
    let doc = Xml::new(&bytes, CAP).unwrap();
    let all: Vec<_> = doc.images().collect::<Result<_, _>>().unwrap();
    assert_eq!(all.len(), 1, "only direct children of the root are images");
    assert_eq!(all[0].index(), 4);
    let other = utf16("<NOTWIM><IMAGE INDEX=\"1\"/></NOTWIM>");
    assert_eq!(Xml::new(&other, CAP).unwrap().images().count(), 0);
}

#[test]
fn entity_bomb_is_refused() {
    let bomb = "<?xml version=\"1.0\"?>
<!DOCTYPE WIM [
  <!ENTITY a \"aaaaaaaaaa\">
  <!ENTITY b \"&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;\">
  <!ENTITY c \"&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;\">
]>
<WIM><IMAGE INDEX=\"1\"><NAME>&c;</NAME></IMAGE></WIM>";
    assert_eq!(new_err(&utf16(bomb)), Error::XmlDoctype);
    // an ENTITY declaration with no DOCTYPE before it is refused too
    assert_eq!(
        new_err(&utf16("<WIM><!ENTITY a \"b\"></WIM>")),
        Error::XmlEntity
    );
    // a bare reference to anything undeclared or unknown
    assert_eq!(
        new_err(&utf16(
            "<WIM><IMAGE INDEX=\"1\"><NAME>&foo;</NAME></IMAGE></WIM>"
        )),
        Error::XmlEntity
    );
    // in an attribute value as well
    assert_eq!(
        new_err(&utf16("<WIM><IMAGE INDEX=\"&foo;\"/></WIM>")),
        Error::XmlEntity
    );
    // unterminated, empty, a lookalike and a bad numeric reference
    for body in [
        "&amp",
        "&;",
        "&LT;",
        "&#;",
        "&#x;",
        "&#0;",
        "&#xD800;",
        "&#x110000;",
        "&#12a;",
        "&#xZ;",
    ] {
        let xml = format!("<WIM><NAME>{body}</NAME></WIM>");
        assert_eq!(new_err(&utf16(&xml)), Error::XmlEntity, "{body}");
    }
}

#[test]
fn predefined_and_numeric_references_decode() {
    let name = first_image(
        "<WIM><IMAGE INDEX=\"1\"><NAME>&lt;&gt;&amp;&quot;&apos;&#65;&#x42;&#x1F600;</NAME></IMAGE></WIM>",
    )
    .unwrap();
    assert_eq!(name, "<>&\"'AB\u{1F600}");
}

#[test]
fn cdata_is_unsupported_not_misread() {
    assert_eq!(
        new_err(&utf16("<WIM><NAME><![CDATA[x]]></NAME></WIM>")),
        Error::XmlUnsupportedMarkup
    );
}

#[test]
fn missing_bom_is_reported() {
    let mut bytes = utf16(PAPER);
    bytes.drain(..2);
    assert_eq!(new_err(&bytes), Error::XmlMissingBom);
    // a big-endian BOM is not the little-endian one
    let mut be = utf16(PAPER);
    be[0] = 0xFE;
    be[1] = 0xFF;
    assert_eq!(new_err(&be), Error::XmlMissingBom);
    assert_eq!(new_err(&[]), Error::XmlMissingBom);
    assert_eq!(new_err(&[0xFF, 0xFE][..1]), Error::XmlOddLength);
}

#[test]
fn bom_alone_is_malformed() {
    assert_eq!(new_err(&[0xFF, 0xFE]), Error::XmlMalformed);
}

#[test]
fn odd_length_is_refused() {
    let mut bytes = utf16(PAPER);
    bytes.push(0);
    assert_eq!(new_err(&bytes), Error::XmlOddLength);
}

#[test]
fn cap_is_exact() {
    let bytes = utf16(PAPER);
    assert!(Xml::new(&bytes, bytes.len()).is_ok());
    assert_eq!(
        Xml::new(&bytes, bytes.len() - 1).unwrap_err(),
        Error::XmlTooLarge
    );
    assert_eq!(Xml::new(&bytes, 0).unwrap_err(), Error::XmlTooLarge);
}

#[test]
fn malformed_structure_is_refused() {
    for xml in [
        "<WIM><IMAGE INDEX=\"1\"></WIM>",
        "<WIM></IMAGE></WIM>",
        "<WIM><a></b></WIM>",
        "<WIM><ab></a></WIM>",
        "<WIM><a></ab></WIM>",
        "<WIM>",
        "<WIM></WIM><WIM></WIM>",
        "</WIM>",
        "text<WIM></WIM>",
        "<WIM></WIM>text",
        "<WIM",
        "<WIM><IMAGE INDEX=\"1></IMAGE></WIM>",
        "<WIM><IMAGE INDEX=1/></WIM>",
        "<WIM><IMAGE INDEX></WIM>",
        "<WIM><IMAGE INDEX=\"a<b\"/></WIM>",
        "<WIM><!-- never closed </WIM>",
        "<?xml never closed <WIM/>",
        "<WIM><></WIM>",
        "<WIM/ >",
        "",
    ] {
        assert_eq!(new_err(&utf16(xml)), Error::XmlMalformed, "{xml}");
    }
}

fn nested(depth: usize) -> String {
    let mut s = String::new();
    for _ in 0..depth {
        s.push_str("<a>");
    }
    for _ in 0..depth {
        s.push_str("</a>");
    }
    s
}

#[test]
fn depth_cap_is_exact() {
    assert!(Xml::new(&utf16(&nested(MAX_DEPTH)), CAP).is_ok());
    assert_eq!(new_err(&utf16(&nested(MAX_DEPTH + 1))), Error::XmlTooDeep);
    // a self-closing element counts as one open element while it is open
    let mut deep = String::new();
    for _ in 0..MAX_DEPTH {
        deep.push_str("<a>");
    }
    deep.push_str("<b/>");
    assert_eq!(new_err(&utf16(&deep)), Error::XmlTooDeep);
}

#[test]
fn numbers_are_checked() {
    let build = |dirs: &str, hi: &str| {
        utf16(&format!(
            "<WIM><IMAGE INDEX=\"1\"><DIRCOUNT>{dirs}</DIRCOUNT><CREATIONTIME><HIGHPART>{hi}</HIGHPART><LOWPART>0x0</LOWPART></CREATIONTIME></IMAGE></WIM>"
        ))
    };
    let ok = build(" 18446744073709551615 ", "0xFFFFFFFF");
    let img = Xml::new(&ok, CAP)
        .unwrap()
        .images()
        .next()
        .unwrap()
        .unwrap();
    assert_eq!(img.dir_count(), Ok(Some(u64::MAX)));
    assert_eq!(img.creation_time(), Ok(Some(0xFFFF_FFFF_0000_0000)));
    for bad in [
        "18446744073709551616",
        "-1",
        " ",
        "1 2",
        "0x10",
        "1e3",
        "+1",
    ] {
        let b = build(bad, "0x0");
        let img = Xml::new(&b, CAP).unwrap().images().next().unwrap().unwrap();
        assert_eq!(img.dir_count(), Err(Error::XmlBadNumber), "{bad:?}");
    }
    for bad in ["0x100000000", "FFFF", "0x", "0xG", " ", "0X-1", "x1"] {
        let b = build("1", bad);
        let img = Xml::new(&b, CAP).unwrap().images().next().unwrap().unwrap();
        assert_eq!(img.creation_time(), Err(Error::XmlBadNumber), "{bad:?}");
    }
    // hex digits of both cases, and an uppercase prefix
    for (text, want) in [("0xaB", 0xAB), ("0XfF", 0xFF), ("0x09", 9), ("0xAf", 0xAF)] {
        let b = build("1", text);
        let img = Xml::new(&b, CAP).unwrap().images().next().unwrap().unwrap();
        assert_eq!(img.creation_time(), Ok(Some(want << 32)), "{text}");
    }
}

#[test]
fn one_time_part_alone_is_malformed() {
    let b = utf16(
        "<WIM><IMAGE INDEX=\"1\"><CREATIONTIME><HIGHPART>0x1</HIGHPART></CREATIONTIME></IMAGE></WIM>",
    );
    let img = Xml::new(&b, CAP).unwrap().images().next().unwrap().unwrap();
    assert_eq!(img.creation_time(), Err(Error::XmlMalformed));
}

#[test]
fn index_is_checked() {
    for (index, want) in [
        ("0", Ok(0)),
        ("4294967295", Ok(u32::MAX)),
        ("4294967296", Err(Error::XmlBadNumber)),
        ("x", Err(Error::XmlBadNumber)),
        ("", Err(Error::XmlBadNumber)),
        ("-1", Err(Error::XmlBadNumber)),
    ] {
        let b = utf16(&format!("<WIM><IMAGE INDEX=\"{index}\"/></WIM>"));
        let item = Xml::new(&b, CAP).unwrap().images().next().unwrap();
        assert_eq!(item.map(|i| i.index()), want, "{index:?}");
    }
    // a missing INDEX is reported, and the walk goes on to the next image
    let b = utf16("<WIM><IMAGE NAME=\"1\"/><IMAGE INDEX=\"2\"/></WIM>");
    let items: Vec<_> = Xml::new(&b, CAP).unwrap().images().collect();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].as_ref().unwrap_err(), &Error::XmlMalformed);
    assert_eq!(items[1].as_ref().unwrap().index(), 2);
    // INDEX is found after another attribute
    let b = utf16("<WIM><IMAGE A=\"1\" INDEX=\"5\"/></WIM>");
    let item = Xml::new(&b, CAP).unwrap().images().next().unwrap().unwrap();
    assert_eq!(item.index(), 5);
}

#[test]
fn unpaired_surrogate_becomes_replacement_character() {
    let mut bytes = utf16("<WIM><IMAGE INDEX=\"1\"><NAME>");
    for u in [0x0041u16, 0xD800, 0x0042, 0xDC00, 0xD83D, 0xDE00, 0xD83D] {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    bytes.extend_from_slice(&utf16("</NAME></IMAGE></WIM>")[2..]);
    let doc = Xml::new(&bytes, CAP).unwrap();
    let image = doc.images().next().unwrap().unwrap();
    let name = image.name().unwrap();
    assert_eq!(
        name.chars().collect::<String>(),
        "A\u{FFFD}B\u{FFFD}\u{1F600}\u{FFFD}"
    );
    // the units are passed through untouched
    assert_eq!(
        name.units().collect::<Vec<_>>(),
        [0x41, 0xD800, 0x42, 0xDC00, 0xD83D, 0xDE00, 0xD83D]
    );
    assert!(!name.eq_ascii("A"));
}

#[test]
fn eq_ascii_is_exact() {
    let b = utf16("<WIM><IMAGE INDEX=\"1\"><NAME>Win</NAME></IMAGE></WIM>");
    let img = Xml::new(&b, CAP).unwrap().images().next().unwrap().unwrap();
    let name = img.name().unwrap();
    assert!(name.eq_ascii("Win"));
    assert!(!name.eq_ascii("win"));
    assert!(!name.eq_ascii("Wi"));
    assert!(!name.eq_ascii("Wind"));
    assert!(!name.eq_ascii("W\u{ee}n"));
    assert_eq!(name.raw_bytes().len(), 6);
}

#[test]
fn never_panics_on_truncation_or_byte_flips() {
    let sample = utf16(
        "<?xml version=\"1.0\"?><WIM><IMAGE INDEX=\"1\"><NAME>a&amp;&#x1F600;b</NAME>\
         <DIRCOUNT>5</DIRCOUNT><CREATIONTIME><HIGHPART>0x1</HIGHPART><LOWPART>0x2</LOWPART></CREATIONTIME>\
         <!-- c --><X Y='z'/></IMAGE></WIM>",
    );
    let exercise = |bytes: &[u8]| {
        if let Ok(doc) = Xml::new(bytes, CAP) {
            for item in doc.images().flatten() {
                let _ = item.dir_count();
                let _ = item.file_count();
                let _ = item.total_bytes();
                let _ = item.creation_time();
                let _ = item.last_modification_time();
                for t in [item.name(), item.description(), item.flags()]
                    .into_iter()
                    .flatten()
                {
                    let _ = t.chars().count();
                    let _ = t.units().count();
                    let _ = t.eq_ascii("a");
                }
            }
        }
    };
    exercise(&sample);
    for len in 0..=sample.len() {
        exercise(&sample[..len]);
    }
    for i in 0..sample.len() {
        for v in [0x00u8, 0xFF, 0x26, 0x3C] {
            let mut copy = sample.clone();
            copy[i] = v;
            exercise(&copy);
        }
    }
    // the paper's sample too
    let paper = utf16(PAPER);
    for len in 0..=paper.len() {
        exercise(&paper[..len]);
    }
}

#[test]
fn the_first_text_of_a_field_wins() {
    // a repeated element: the first value is kept, the second ignored
    let bytes = utf16(
        "<WIM><IMAGE INDEX=\"1\"><DIRCOUNT>3</DIRCOUNT><DIRCOUNT>9</DIRCOUNT>\
         <NAME>a</NAME><NAME>b</NAME></IMAGE></WIM>",
    );
    let doc = Xml::new(&bytes, CAP).unwrap();
    let image = doc.images().next().unwrap().unwrap();
    assert_eq!(image.dir_count(), Ok(Some(3)));
    assert!(image.name().unwrap().eq_ascii("a"));
}
