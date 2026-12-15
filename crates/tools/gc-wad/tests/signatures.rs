use gc_wad::{SignatureStatus, Ticket, signature_status};
#[test]
fn verifies_openssl_rsa_signature_and_rejects_changed_body_and_signature() {
    let ticket = include_bytes!("fixtures/rsa-ticket.bin");
    let certificate = include_bytes!("fixtures/rsa-cert.bin");
    Ticket::parse(ticket).unwrap();
    assert_eq!(
        signature_status(ticket, certificate).unwrap(),
        SignatureStatus::ValidRsa
    );
    let mut altered = *ticket;
    altered[0x200] ^= 1;
    assert_eq!(
        signature_status(&altered, certificate).unwrap(),
        SignatureStatus::Invalid
    );
    let mut altered = *ticket;
    altered[4] ^= 1;
    assert_eq!(
        signature_status(&altered, certificate).unwrap(),
        SignatureStatus::Invalid
    );
    assert!(signature_status(ticket, &certificate[..certificate.len() - 1]).is_err());
}

#[test]
fn keyless_diagnostic_distinguishes_unsigned_unchecked_and_matching_metadata() {
    use gc_wad::{SignatureEvidence, inspect_metadata_signature};
    let ticket = include_bytes!("fixtures/rsa-ticket.bin");
    let certificate = include_bytes!("fixtures/rsa-cert.bin");
    assert_eq!(
        inspect_metadata_signature(ticket, certificate).unwrap(),
        SignatureEvidence::MatchesSuppliedCertificate
    );
    assert_eq!(
        inspect_metadata_signature(ticket, &[]).unwrap(),
        SignatureEvidence::NotChecked
    );
    let mut changed = *ticket;
    changed[0x200] ^= 1;
    assert_eq!(
        inspect_metadata_signature(&changed, certificate).unwrap(),
        SignatureEvidence::Invalid
    );
    let mut unsigned = *ticket;
    unsigned[4..260].fill(0);
    assert_eq!(
        inspect_metadata_signature(&unsigned, &[]).unwrap(),
        SignatureEvidence::Unsigned
    );
    assert!(inspect_metadata_signature(&ticket[..30], certificate).is_err());
    assert!(inspect_metadata_signature(ticket, &certificate[..certificate.len() - 1]).is_err());
}
