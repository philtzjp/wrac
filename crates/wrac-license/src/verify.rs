//! License token verification.
//!
//! Tokens are compact JWS (JWT) signed with Ed25519. Everything the server contract
//! fixes is checked; any mismatch rejects the token. The algorithm comes from this
//! code, never from the token, so `alg: none` or HMAC confusion cannot apply.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::{Signature, VerifyingKey};
use sha2::{Digest, Sha256};

use crate::config::{TOKEN_ISSUER, TOKEN_TYPE};
use crate::hex::encode_hex;
use crate::types::{TokenClaims, TokenExpectation, TokenHeader, TokenVerificationError};

const KEY_ID_LENGTH: usize = 16;

/// `kid` of a public key: the first 16 hex characters of SHA-256 over the raw 32-byte key.
pub fn key_id(public_key: &VerifyingKey) -> String {
    let digest = Sha256::digest(public_key.as_bytes());
    let mut key_id = encode_hex(&digest);
    key_id.truncate(KEY_ID_LENGTH);
    key_id
}

pub fn verify_token(
    token: &str,
    expectation: &TokenExpectation<'_>,
) -> Result<TokenClaims, TokenVerificationError> {
    let mut segments = token.split('.');
    let (Some(header_segment), Some(payload_segment), Some(signature_segment), None) = (
        segments.next(),
        segments.next(),
        segments.next(),
        segments.next(),
    ) else {
        return Err(TokenVerificationError::Malformed);
    };

    let header: TokenHeader = serde_json::from_slice(&decode_segment(header_segment)?)
        .map_err(|_| TokenVerificationError::MalformedHeader)?;
    if header.alg != "EdDSA" {
        return Err(TokenVerificationError::UnsupportedAlgorithm(header.alg));
    }
    if header.typ.as_deref() != Some(TOKEN_TYPE) {
        return Err(TokenVerificationError::WrongType);
    }
    if header.kid.as_deref() != Some(key_id(expectation.public_key).as_str()) {
        return Err(TokenVerificationError::WrongKeyId);
    }

    let signature_bytes: [u8; 64] = decode_segment(signature_segment)?
        .try_into()
        .map_err(|_| TokenVerificationError::BadSignature)?;
    let signature = Signature::from_bytes(&signature_bytes);
    let signing_input_length = header_segment.len() + 1 + payload_segment.len();
    let signing_input = token
        .get(..signing_input_length)
        .ok_or(TokenVerificationError::Malformed)?;
    expectation
        .public_key
        .verify_strict(signing_input.as_bytes(), &signature)
        .map_err(|_| TokenVerificationError::BadSignature)?;

    // Claims are parsed only after the signature holds, so nothing unauthenticated
    // influences the decision.
    let claims: TokenClaims = serde_json::from_slice(&decode_segment(payload_segment)?)
        .map_err(|_| TokenVerificationError::MalformedPayload)?;
    if claims.iss != TOKEN_ISSUER {
        return Err(TokenVerificationError::WrongIssuer);
    }
    if claims.aud != expectation.plugin.audience() {
        return Err(TokenVerificationError::WrongAudience);
    }
    if claims.plugin_id != expectation.plugin.license_id() {
        return Err(TokenVerificationError::WrongPlugin);
    }
    if claims.machine_id != expectation.machine_id {
        return Err(TokenVerificationError::WrongMachine);
    }
    if claims.license_key != expectation.license_key {
        return Err(TokenVerificationError::WrongLicenseKey);
    }
    if claims.exp <= expectation.now_unix_seconds {
        return Err(TokenVerificationError::Expired);
    }
    Ok(claims)
}

fn decode_segment(segment: &str) -> Result<Vec<u8>, TokenVerificationError> {
    URL_SAFE_NO_PAD
        .decode(segment)
        .map_err(|_| TokenVerificationError::Malformed)
}

#[cfg(test)]
mod tests {
    use base64::Engine;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use ed25519_dalek::{Signer, SigningKey};
    use serde_json::{Value, json};

    use super::{key_id, verify_token};
    use crate::types::{LicensedPlugin, TokenExpectation, TokenVerificationError};

    const NOW: u64 = 1_800_000_000;
    const MACHINE_ID: &str = "4f1c9a7e2b6d3c8f0a5e9b1d7c3f6a2e8b4d0c9f1a7e3b5d2c8f6a0e4b9d1c7f";
    const LICENSE_KEY: &str = "ABCD-EFGH-IJKL-MNOP";

    fn signing_key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn valid_header(key: &SigningKey) -> Value {
        json!({
            "alg": "EdDSA",
            "typ": "wrac-license+jwt",
            "kid": key_id(&key.verifying_key()),
        })
    }

    fn valid_claims() -> Value {
        json!({
            "license_key": LICENSE_KEY,
            "plugin_id": "numsec",
            "machine_id": MACHINE_ID,
            "iss": "https://license.philtz.com",
            "aud": "wrac:numsec",
            "iat": NOW - 60,
            "exp": NOW + 3600,
        })
    }

    fn sign(key: &SigningKey, header: &Value, claims: &Value) -> String {
        let header = URL_SAFE_NO_PAD.encode(header.to_string());
        let claims = URL_SAFE_NO_PAD.encode(claims.to_string());
        let signing_input = format!("{header}.{claims}");
        let signature = key.sign(signing_input.as_bytes());
        format!(
            "{signing_input}.{}",
            URL_SAFE_NO_PAD.encode(signature.to_bytes())
        )
    }

    fn verify_with(
        token: &str,
        key: &SigningKey,
    ) -> Result<crate::types::TokenClaims, TokenVerificationError> {
        let public_key = key.verifying_key();
        verify_token(
            token,
            &TokenExpectation {
                public_key: &public_key,
                plugin: LicensedPlugin::Numsec,
                machine_id: MACHINE_ID,
                license_key: LICENSE_KEY,
                now_unix_seconds: NOW,
            },
        )
    }

    fn token_with_claim(key: &SigningKey, name: &str, value: Value) -> String {
        let mut claims = valid_claims();
        claims[name] = value;
        sign(key, &valid_header(key), &claims)
    }

    #[test]
    fn accepts_a_valid_token() {
        let key = signing_key(7);
        let token = sign(&key, &valid_header(&key), &valid_claims());
        let claims = verify_with(&token, &key).expect("valid token must verify");
        assert_eq!(claims.exp, NOW + 3600);
        assert_eq!(claims.plugin_id, "numsec");
    }

    #[test]
    fn key_id_is_sixteen_hex_characters_of_sha256() {
        let key = signing_key(7);
        let key_id = key_id(&key.verifying_key());
        assert_eq!(key_id.len(), 16);
        assert!(key_id.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn rejects_a_tampered_payload() {
        let key = signing_key(7);
        let token = sign(&key, &valid_header(&key), &valid_claims());
        let segments: Vec<&str> = token.split('.').collect();
        let mut claims = valid_claims();
        claims["exp"] = json!(NOW + 10 * 365 * 24 * 3600);
        let tampered = format!(
            "{}.{}.{}",
            segments[0],
            URL_SAFE_NO_PAD.encode(claims.to_string()),
            segments[2]
        );
        assert_eq!(
            verify_with(&tampered, &key),
            Err(TokenVerificationError::BadSignature)
        );
    }

    #[test]
    fn rejects_a_tampered_signature() {
        let key = signing_key(7);
        let token = sign(&key, &valid_header(&key), &valid_claims());
        let mut segments: Vec<String> = token.split('.').map(str::to_string).collect();
        let mut signature = URL_SAFE_NO_PAD.decode(&segments[2]).expect("signature");
        signature[0] ^= 0x01;
        segments[2] = URL_SAFE_NO_PAD.encode(signature);
        assert_eq!(
            verify_with(&segments.join("."), &key),
            Err(TokenVerificationError::BadSignature)
        );
    }

    #[test]
    fn rejects_a_token_signed_by_another_key() {
        let trusted = signing_key(7);
        let attacker = signing_key(9);
        // Claims the trusted kid but is signed by another key.
        let token = sign(&attacker, &valid_header(&trusted), &valid_claims());
        assert_eq!(
            verify_with(&token, &trusted),
            Err(TokenVerificationError::BadSignature)
        );
    }

    #[test]
    fn rejects_a_wrong_key_id() {
        let trusted = signing_key(7);
        let attacker = signing_key(9);
        let token = sign(&attacker, &valid_header(&attacker), &valid_claims());
        assert_eq!(
            verify_with(&token, &trusted),
            Err(TokenVerificationError::WrongKeyId)
        );
    }

    #[test]
    fn rejects_an_expired_token() {
        let key = signing_key(7);
        let token = token_with_claim(&key, "exp", json!(NOW));
        assert_eq!(
            verify_with(&token, &key),
            Err(TokenVerificationError::Expired)
        );
    }

    #[test]
    fn rejects_a_wrong_audience() {
        let key = signing_key(7);
        let token = token_with_claim(&key, "aud", json!("wrac:roomy"));
        assert_eq!(
            verify_with(&token, &key),
            Err(TokenVerificationError::WrongAudience)
        );
    }

    #[test]
    fn rejects_a_wrong_issuer() {
        let key = signing_key(7);
        let token = token_with_claim(&key, "iss", json!("https://evil.example"));
        assert_eq!(
            verify_with(&token, &key),
            Err(TokenVerificationError::WrongIssuer)
        );
    }

    #[test]
    fn rejects_a_wrong_type() {
        let key = signing_key(7);
        let mut header = valid_header(&key);
        header["typ"] = json!("JWT");
        let token = sign(&key, &header, &valid_claims());
        assert_eq!(
            verify_with(&token, &key),
            Err(TokenVerificationError::WrongType)
        );
    }

    #[test]
    fn rejects_a_missing_type() {
        let key = signing_key(7);
        let mut header = valid_header(&key);
        header.as_object_mut().expect("object").remove("typ");
        let token = sign(&key, &header, &valid_claims());
        assert_eq!(
            verify_with(&token, &key),
            Err(TokenVerificationError::WrongType)
        );
    }

    #[test]
    fn rejects_algorithms_other_than_eddsa() {
        let key = signing_key(7);
        for algorithm in ["none", "HS256", "RS256"] {
            let mut header = valid_header(&key);
            header["alg"] = json!(algorithm);
            let token = sign(&key, &header, &valid_claims());
            assert_eq!(
                verify_with(&token, &key),
                Err(TokenVerificationError::UnsupportedAlgorithm(
                    algorithm.to_string()
                ))
            );
        }
    }

    #[test]
    fn rejects_a_token_for_another_machine() {
        let key = signing_key(7);
        let token = token_with_claim(&key, "machine_id", json!("0".repeat(64)));
        assert_eq!(
            verify_with(&token, &key),
            Err(TokenVerificationError::WrongMachine)
        );
    }

    #[test]
    fn rejects_a_token_for_another_plugin() {
        let key = signing_key(7);
        let token = token_with_claim(&key, "plugin_id", json!("roomy"));
        assert_eq!(
            verify_with(&token, &key),
            Err(TokenVerificationError::WrongPlugin)
        );
    }

    #[test]
    fn rejects_a_token_for_another_license_key() {
        let key = signing_key(7);
        let token = token_with_claim(&key, "license_key", json!("OTHER-KEY"));
        assert_eq!(
            verify_with(&token, &key),
            Err(TokenVerificationError::WrongLicenseKey)
        );
    }

    #[test]
    fn rejects_malformed_tokens() {
        let key = signing_key(7);
        for token in ["", "a.b", "a.b.c.d", "!!.??.**"] {
            assert!(
                verify_with(token, &key).is_err(),
                "{token:?} must be rejected"
            );
        }
    }
}
