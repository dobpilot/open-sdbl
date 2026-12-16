use open_sdbl::metadata::{ExternalReport, ExternalReportSource, decode_stored_external_report};

const ERF: &[u8] = include_bytes!("fixtures/pgwire-external-report/ExternalProbe.erf");
const STORED: &[u8] = include_bytes!("fixtures/pgwire-external-report/stored.bin");
const LIMIT: usize = 1024 * 1024;

#[test]
fn external_report_decodes_the_platform_package_and_stored_binary() {
    let bytes = decode_stored_external_report(STORED, LIMIT).unwrap();
    assert_eq!(bytes, ERF);
    let report = ExternalReport::parse(&bytes, LIMIT).unwrap();
    let resources = report.resources();
    assert_eq!(resources.len(), 5);
    assert!(matches!(
        resources[0].read().unwrap(),
        ExternalReportSource::Bsl(text) if text.contains("Возврат 1;")
    ));
    let form = resources
        .iter()
        .find(|resource| resource.path().ends_with(".ProbeForm.Модуль.bsl"))
        .unwrap();
    assert!(matches!(
        form.read().unwrap(),
        ExternalReportSource::Bsl(text) if text.contains("Процедура ProbeForm()")
    ));
}

#[test]
fn external_report_rejects_incomplete_packages_and_enforces_limits() {
    for bytes in [&ERF[..16], &ERF[..ERF.len() / 2]] {
        assert!(ExternalReport::parse(bytes, LIMIT).is_err());
    }
    assert!(ExternalReport::parse(ERF, ERF.len() - 1).is_err());
    assert!(decode_stored_external_report(STORED, STORED.len() - 1).is_err());
    assert!(decode_stored_external_report(&STORED[..STORED.len() / 2], LIMIT).is_err());

    let mut decoded =
        open_sdbl::metadata::inflate_raw_deflate_bounded(&STORED[18..], LIMIT).unwrap();
    let length_offset = 8 + u64::from_le_bytes(decoded[..8].try_into().unwrap()) as usize + 4;
    decoded[length_offset] ^= 1;
    // One final uncompressed DEFLATE block.
    let size = u16::try_from(decoded.len()).unwrap();
    let mut invalid = STORED[..18].to_vec();
    invalid.push(1);
    invalid.extend_from_slice(&size.to_le_bytes());
    invalid.extend_from_slice(&(!size).to_le_bytes());
    invalid.extend_from_slice(&decoded);
    assert!(decode_stored_external_report(&invalid, LIMIT).is_err());
}

#[test]
fn processor_resources_use_their_own_class_and_form_collection() {
    let stored = include_bytes!("fixtures/pgwire-external-report/processor.bin");
    let bytes = decode_stored_external_report(stored, LIMIT).unwrap();
    let processor = ExternalReport::parse(&bytes, LIMIT).unwrap();
    let resources = processor.resources();
    assert_eq!(resources.len(), 5);
    assert_eq!(resources[0].path(), "ВнешняяОбработка.ExternalProbe");
    assert!(matches!(resources[0].read().unwrap(),
        ExternalReportSource::Bsl(text) if text.contains("Возврат 1;")));
    let form = resources
        .iter()
        .find(|r| r.path().ends_with(".ProbeForm.Модуль.bsl"))
        .unwrap();
    assert!(
        matches!(form.read().unwrap(),ExternalReportSource::Bsl(text) if text.contains("ProbeForm"))
    );
}
