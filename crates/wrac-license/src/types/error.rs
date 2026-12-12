use thiserror::Error;

/// Why a license token was rejected. Any of these means the plugin is unlicensed.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TokenVerificationError {
    #[error("the token is not a compact JWS")]
    Malformed,
    #[error("the token header is not valid JSON")]
    MalformedHeader,
    #[error("the token payload is not valid JSON")]
    MalformedPayload,
    #[error("the token algorithm {0:?} is not EdDSA")]
    UnsupportedAlgorithm(String),
    #[error("the token type is not wrac-license+jwt")]
    WrongType,
    #[error("the token key id does not match the embedded public key")]
    WrongKeyId,
    #[error("the token signature is invalid")]
    BadSignature,
    #[error("the token issuer is not the Philtz license server")]
    WrongIssuer,
    #[error("the token audience is not this plugin")]
    WrongAudience,
    #[error("the token was issued for another plugin")]
    WrongPlugin,
    #[error("the token was issued for another machine")]
    WrongMachine,
    #[error("the token was issued for another license key")]
    WrongLicenseKey,
    #[error("the token has expired")]
    Expired,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum MachineIdError {
    #[error("this operating system has no supported machine identifier")]
    UnsupportedPlatform,
    #[error("the machine identifier could not be read: {0}")]
    Unavailable(String),
    #[error("the machine identifier is empty")]
    Empty,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LicenseStoreError {
    #[error("the user configuration directory could not be determined")]
    NoConfigDirectory,
    #[error("the license file could not be read: {0}")]
    Read(String),
    #[error("the license file is corrupt: {0}")]
    Corrupt(String),
    #[error("the license file could not be written: {0}")]
    Write(String),
    #[error("the license file could not be removed: {0}")]
    Remove(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PublicKeyError {
    #[error("the embedded public key is not configured in this build")]
    NotConfigured,
    #[error("the embedded public key is not a valid Ed25519 point")]
    InvalidPoint,
}

/// Failures talking to the license server, split by the status codes in the server contract.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LicenseServerError {
    #[error("the license server could not be reached: {0}")]
    Transport(String),
    #[error("the request was rejected as invalid: {detail}")]
    InvalidRequest { detail: String },
    #[error("the license key is not known")]
    UnknownLicenseKey,
    #[error("the license is revoked or not valid for this plugin: {detail}")]
    Forbidden { detail: String },
    #[error("the license is already registered on the maximum number of devices")]
    DeviceLimitReached,
    #[error("too many requests; try again later")]
    RateLimited,
    #[error("the license server answered with status {status}: {detail}")]
    UnexpectedStatus { status: u16, detail: String },
    #[error("the license server response is invalid: {0}")]
    InvalidResponse(String),
    #[error("the license server issued a token that failed verification: {0}")]
    IssuedTokenRejected(TokenVerificationError),
}
