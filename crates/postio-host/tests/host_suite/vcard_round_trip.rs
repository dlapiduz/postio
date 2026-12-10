use postio_host::vcard::{
    ExportPerson, Member, ParsedCard, ParsedPerson, export, export_group, parse,
};

const V3_VCF: &str = "\
BEGIN:VCARD\r\n\
VERSION:3.0\r\n\
UID:urn:uuid:4fbe8971-0bc3-424c-9c26-36c3e1eff6b1\r\n\
FN:Ada Lovelace\r\n\
N:Lovelace;Ada;;;\r\n\
item1.EMAIL;TYPE=INTERNET,PREF:ada@home.example\r\n\
item1.X-ABLabel:Home\r\n\
EMAIL;TYPE=INTERNET:ada@work.example\r\n\
TEL;TYPE=CELL:+1 555 0100\r\n\
PHOTO;ENCODING=b;TYPE=JPEG:/9j/4AAQSkZJRgABAQ==\r\n\
X-EXAMPLE-VENDOR;CHARSET=UTF-8:kept as is\r\n\
CATEGORIES:Friends,Engines\r\n\
ORG:Analytical Engines\r\n\
NOTE:met at the conference\r\n\
END:VCARD\r\n";

const V4_VCF: &str = "\
BEGIN:VCARD\r\n\
VERSION:4.0\r\n\
UID:urn:uuid:4fbe8971-0bc3-424c-9c26-36c3e1eff6b1\r\n\
FN:Ada Lovelace\r\n\
N:Lovelace;Ada;;;\r\n\
item1.EMAIL;TYPE=home;PREF=1:ada@home.example\r\n\
item1.X-ABLabel:Home\r\n\
EMAIL;TYPE=work:ada@work.example\r\n\
TEL;TYPE=cell;VALUE=uri:tel:+1-555-0100\r\n\
PHOTO:data:image/jpeg;base64,/9j/4AAQSkZJRgABAQ==\r\n\
X-EXAMPLE-VENDOR:kept as is\r\n\
CATEGORIES:Friends,Engines\r\n\
ORG:Analytical Engines\r\n\
NOTE:met at the conference\r\n\
END:VCARD\r\n";

const GROUP_VCF: &str = "\
BEGIN:VCARD\r\n\
VERSION:4.0\r\n\
KIND:group\r\n\
UID:urn:uuid:9b1d6f2e-7c1a-4f7e-8a2b-0c3d4e5f6a7b\r\n\
FN:Family\r\n\
MEMBER:urn:uuid:4fbe8971-0bc3-424c-9c26-36c3e1eff6b1\r\n\
MEMBER:mailto:grace@example.org\r\n\
END:VCARD\r\n";

const MALFORMED_VCF: &str = "\
BEGIN:VCARD\r\n\
VERSION:4.0\r\n\
FN:Grace Hopper\r\n\
EMAIL:grace@example.org\r\n\
END:VCARD\r\n\
BEGIN:VCARD\r\n\
VERSION:4.0\r\n\
FN:Broken\r\n\
this line has no colon\r\n\
EMAIL:broken@example.org\r\n\
END:VCARD\r\n\
BEGIN:VCARD\r\n\
VERSION:4.0\r\n\
FN:Katherine Johnson\r\n\
EMAIL:katherine@example.com\r\n\
END:VCARD\r\n";

fn corpus(name: &str) -> &'static str {
    match name {
        "v3.vcf" => V3_VCF,
        "v4.vcf" => V4_VCF,
        "group.vcf" => GROUP_VCF,
        "malformed.vcf" => MALFORMED_VCF,
        other => panic!("unknown corpus file: {other}"),
    }
}

const MODELLED: &[&str] = &[
    "BEGIN", "END", "VERSION", "UID", "FN", "EMAIL", "ORG", "NOTE", "REV", "KIND", "MEMBER",
];

fn unmodelled(card: &str) -> Vec<String> {
    card.split("\r\n")
        .filter(|line| !line.is_empty())
        .filter(|line| {
            let head = line.split([':', ';']).next().unwrap_or_default();
            let name = head
                .rsplit('.')
                .next()
                .unwrap_or_default()
                .to_ascii_uppercase();
            !MODELLED.contains(&name.as_str())
        })
        .map(str::to_owned)
        .collect()
}

fn person(card: &str) -> ParsedPerson {
    let import = parse(card.as_bytes());
    assert!(import.skipped.is_empty(), "{:?}", import.skipped);
    match import.cards.into_iter().next() {
        Some(ParsedCard::Person(person)) => person,
        other => panic!("not a person: {other:?}"),
    }
}

fn round_trip(card: &str) -> String {
    let parsed = person(card);
    let emails: Vec<(String, bool)> = parsed
        .emails
        .iter()
        .map(|(address, preferred)| (address.address.clone(), *preferred))
        .collect();
    export(
        &ExportPerson {
            uid: parsed.uid.as_deref().unwrap_or("urn:uuid:unused"),
            name: parsed.name.as_deref(),
            emails: &emails,
            organization: parsed.organization.as_deref(),
            note: parsed.note.as_deref(),
        },
        Some(&parsed.raw),
    )
}

#[test]
fn a_4_0_card_keeps_every_unmodelled_line_byte_for_byte() {
    let card = corpus("v4.vcf");
    assert_eq!(unmodelled(&round_trip(card)), unmodelled(card));
}

#[test]
fn a_3_0_card_changes_only_what_4_0_forbids() {
    let out = round_trip(corpus("v3.vcf"));
    assert!(out.contains("VERSION:4.0\r\n"), "{out}");
    assert_eq!(
        unmodelled(&out),
        [
            "N:Lovelace;Ada;;;",
            "item1.X-ABLabel:Home",
            "TEL;TYPE=CELL:+1 555 0100",
            "PHOTO:data:image/jpeg;base64,/9j/4AAQSkZJRgABAQ==",
            "X-EXAMPLE-VENDOR:kept as is",
            "CATEGORIES:Friends,Engines",
        ],
        "ENCODING=b became a data: URI and CHARSET went; nothing else moved"
    );
    assert!(
        out.contains("item1.EMAIL;TYPE=INTERNET;PREF=1:ada@home.example\r\n"),
        "TYPE=PREF became PREF=1, the group prefix kept: {out}"
    );
}

#[test]
fn two_emails_are_one_person_and_pref_marks_the_preferred() {
    for file in ["v3.vcf", "v4.vcf"] {
        let ada = person(corpus(file));
        assert_eq!(ada.name.as_deref(), Some("Ada Lovelace"));
        assert_eq!(ada.organization.as_deref(), Some("Analytical Engines"));
        assert_eq!(ada.note.as_deref(), Some("met at the conference"));
        let emails: Vec<(&str, bool)> = ada
            .emails
            .iter()
            .map(|(a, p)| (a.address.as_str(), *p))
            .collect();
        assert_eq!(
            emails,
            [("ada@home.example", true), ("ada@work.example", false)],
            "{file}"
        );
        assert!(
            ada.raw.contains("CATEGORIES:Friends,Engines"),
            "kept verbatim"
        );
    }
}

#[test]
fn a_group_card_is_a_group_with_its_members() {
    let import = parse(corpus("group.vcf").as_bytes());
    let Some(ParsedCard::Group(group)) = import.cards.into_iter().next() else {
        panic!("not a group");
    };
    assert_eq!(group.name, "Family");
    assert_eq!(
        group.members,
        [
            Member::Uid("urn:uuid:4fbe8971-0bc3-424c-9c26-36c3e1eff6b1".into()),
            Member::Address("grace@example.org".into()),
        ]
    );
    let out = export_group(
        group.uid.as_deref().unwrap_or_default(),
        &group.name,
        &["urn:uuid:4fbe8971-0bc3-424c-9c26-36c3e1eff6b1".to_owned()],
        Some(&group.raw),
    );
    assert!(out.contains("KIND:group\r\n"));
    assert!(out.contains("MEMBER:urn:uuid:4fbe8971-0bc3-424c-9c26-36c3e1eff6b1\r\n"));
    assert!(
        !out.contains("mailto:grace"),
        "members are what the store says now"
    );
}

#[test]
fn a_malformed_card_is_skipped_with_a_reason_and_the_rest_import() {
    let import = parse(corpus("malformed.vcf").as_bytes());
    let names: Vec<String> = import
        .cards
        .iter()
        .filter_map(|card| match card {
            ParsedCard::Person(p) => p.name.clone(),
            ParsedCard::Group(_) => None,
        })
        .collect();
    assert_eq!(names, ["Grace Hopper", "Katherine Johnson"]);
    assert_eq!(import.skipped.len(), 1);
    assert_eq!(import.skipped[0].index, 1, "the second card");
    assert!(!import.skipped[0].reason.is_empty());
}

#[test]
fn a_person_with_no_card_gets_a_fresh_4_0_one() {
    let out = export(
        &ExportPerson {
            uid: "urn:uuid:00000000-0000-4000-8000-000000000001",
            name: Some("Grace Hopper, Rear Admiral"),
            emails: &[
                ("grace@example.org".to_owned(), false),
                ("g@example.org".to_owned(), true),
            ],
            organization: None,
            note: Some("line one\nline two"),
        },
        None,
    );
    assert_eq!(
        out,
        "BEGIN:VCARD\r\nVERSION:4.0\r\n\
         UID:urn:uuid:00000000-0000-4000-8000-000000000001\r\n\
         FN:Grace Hopper\\, Rear Admiral\r\n\
         EMAIL:grace@example.org\r\n\
         EMAIL;PREF=1:g@example.org\r\n\
         NOTE:line one\\nline two\r\n\
         END:VCARD\r\n"
    );
    let back = person(&out);
    assert_eq!(back.name.as_deref(), Some("Grace Hopper, Rear Admiral"));
    assert_eq!(back.note.as_deref(), Some("line one\nline two"));
}

#[test]
fn a_cards_phones_and_title_are_read_for_matching_and_stay_in_the_card() {
    let card = "BEGIN:VCARD\r\nVERSION:4.0\r\nUID:urn:uuid:x\r\nFN:Ada Moreno\r\nEMAIL:ada@example.org\r\nTEL;TYPE=cell:+1 555 0119\r\nTEL:(555) 010-0100\r\nTITLE:Finance lead\r\nORG:Northwind Partners;Finance\r\nEND:VCARD\r\n";
    let parsed = person(card);
    assert_eq!(parsed.phones, ["+1 555 0119", "(555) 010-0100"]);
    assert_eq!(parsed.title.as_deref(), Some("Finance lead"));
    assert_eq!(parsed.organization.as_deref(), Some("Northwind Partners"));
    assert_eq!(unmodelled(&round_trip(card)), unmodelled(card));
}
