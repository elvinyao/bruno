//! NTLM over HTTP messages as Bruno's NTLM client (axios-ntlm, after
//! node-ntlm-client) builds them: an OEM Type 1 negotiate, and a Type 3
//! answer with LMv2/NTLMv2 responses when the server offers the NTLM2 key,
//! or LM/NTLM (v1) responses otherwise.

use super::md4::md4;
use base64::{engine::general_purpose::STANDARD, Engine};
use des::cipher::{BlockCipherEncrypt, KeyInit};
use des::Des;
use hmac::{Mac, SimpleHmac};
use md5::Md5;

const SIGNATURE: &[u8; 8] = b"NTLMSSP\0";
const NEGOTIATE_OEM: u32 = 0x0000_0002;
const REQUEST_TARGET: u32 = 0x0000_0004;
const NEGOTIATE_NTLM_KEY: u32 = 0x0000_0200;
const NEGOTIATE_ALWAYS_SIGN: u32 = 0x0000_8000;
const NEGOTIATE_NTLM2_KEY: u32 = 0x0008_0000;
const NEGOTIATE_TARGET_INFO: u32 = 0x0080_0000;

/// The `Authorization` value of the Type 1 (negotiate) message.
pub(crate) fn type1(workstation: &str, domain: &str) -> String {
    let flags = NEGOTIATE_OEM
        | REQUEST_TARGET
        | NEGOTIATE_NTLM_KEY
        | NEGOTIATE_NTLM2_KEY
        | NEGOTIATE_ALWAYS_SIGN;
    let mut buf = Vec::with_capacity(32 + domain.len() + workstation.len());
    buf.extend_from_slice(SIGNATURE);
    buf.extend_from_slice(&1u32.to_le_bytes());
    buf.extend_from_slice(&flags.to_le_bytes());
    let mut data = Vec::new();
    let mut offset = 32u32;
    for text in [domain, workstation] {
        let bytes = &oem(text);
        buf.extend_from_slice(&(bytes.len() as u16).to_le_bytes());
        buf.extend_from_slice(&(bytes.len() as u16).to_le_bytes());
        buf.extend_from_slice(&(if bytes.is_empty() { 0 } else { offset }).to_le_bytes());
        data.extend_from_slice(bytes);
        offset += bytes.len() as u32;
    }
    buf.extend_from_slice(&data);
    format!("NTLM {}", STANDARD.encode(buf))
}

/// A decoded Type 2 (challenge) message.
#[derive(Debug, Clone)]
pub(crate) struct Type2 {
    pub flags: u32,
    pub challenge: [u8; 8],
    pub target_info: Vec<u8>,
}

impl Type2 {
    fn oem(&self) -> bool {
        self.flags & NEGOTIATE_OEM != 0
    }

    fn encode(&self, text: &str) -> Vec<u8> {
        if self.oem() {
            oem(text)
        } else {
            utf16(text)
        }
    }
}

/// ntlm-client's OEM strings, `Buffer.write(text, 'ascii')`: the low byte
/// of each UTF-16 unit.
fn oem(text: &str) -> Vec<u8> {
    text.encode_utf16().map(|unit| unit as u8).collect()
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn u16_at(buf: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(buf.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(buf: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(buf.get(at..at + 4)?.try_into().ok()?))
}

/// The Type 2 message in one `WWW-Authenticate` value (`NTLM <base64>`).
pub(crate) fn decode_type2(header: &str) -> Option<Type2> {
    let token = header.trim();
    let token = token
        .get(..4)
        .filter(|scheme| scheme.eq_ignore_ascii_case("ntlm"))
        .map(|_| token[4..].trim_start())?;
    let token = token.split([',', ' ', '\t']).next()?;
    let buf = STANDARD.decode(token).ok()?;
    if buf.get(..8)? != SIGNATURE || u32_at(&buf, 8)? != 2 {
        return None;
    }
    let flags = u32_at(&buf, 20)?;
    let challenge: [u8; 8] = buf.get(24..32)?.try_into().ok()?;
    let slice = |len_at: usize, offset_at: usize| -> Option<&[u8]> {
        let len = u16_at(&buf, len_at)? as usize;
        if len == 0 {
            return Some(&[]);
        }
        let offset = u32_at(&buf, offset_at)? as usize;
        if offset < 32 {
            return None;
        }
        buf.get(offset..offset + len)
    };
    // The target name is read only to check its bounds: like Bruno, the
    // Type 3 signs the Domain field as entered, even when it is empty.
    slice(12, 16)?;
    let target_info = if flags & NEGOTIATE_TARGET_INFO != 0 {
        slice(40, 44)?.to_vec()
    } else {
        Vec::new()
    };
    Some(Type2 {
        flags,
        challenge,
        target_info,
    })
}

fn hmac_md5(key: &[u8], parts: &[&[u8]]) -> [u8; 16] {
    let mut mac = SimpleHmac::<Md5>::new_from_slice(key).expect("HMAC accepts any key length");
    for part in parts {
        mac.update(part);
    }
    mac.finalize().into_bytes().into()
}

/// NTOWFv1: MD4 of the UTF-16LE password.
pub(crate) fn nt_hash(password: &str) -> [u8; 16] {
    md4(&utf16(password))
}

/// LMOWFv1: the first 14 characters of the password, upper-cased and
/// written as OEM bytes into 14 zero bytes, as two DES keys encrypting
/// `KGS!@#$%`.
pub(crate) fn lm_hash(password: &str) -> [u8; 16] {
    let units: Vec<u16> = password.encode_utf16().take(14).collect();
    let first = String::from_utf16_lossy(&units).to_uppercase();
    let mut key = [0u8; 14];
    for (slot, byte) in key.iter_mut().zip(oem(&first)) {
        *slot = byte;
    }
    let mut out = [0u8; 16];
    out[..8].copy_from_slice(&des(&key[..7], b"KGS!@#$%"));
    out[8..].copy_from_slice(&des(&key[7..], b"KGS!@#$%"));
    out
}

fn des(key7: &[u8], message: &[u8; 8]) -> [u8; 8] {
    let k = key7;
    let key = [
        k[0],
        (k[0] << 7) | (k[1] >> 1),
        (k[1] << 6) | (k[2] >> 2),
        (k[2] << 5) | (k[3] >> 3),
        (k[3] << 4) | (k[4] >> 4),
        (k[4] << 3) | (k[5] >> 5),
        (k[5] << 2) | (k[6] >> 6),
        k[6] << 1,
    ];
    let cipher = Des::new(&key.into());
    let mut block = (*message).into();
    cipher.encrypt_block(&mut block);
    block.into()
}

/// The 24-byte v1 response: the hash padded to 21 bytes as three DES keys
/// encrypting the server challenge.
pub(crate) fn v1_response(hash: &[u8; 16], challenge: &[u8; 8]) -> [u8; 24] {
    let mut padded = [0u8; 21];
    padded[..16].copy_from_slice(hash);
    let mut out = [0u8; 24];
    for i in 0..3 {
        out[i * 8..i * 8 + 8].copy_from_slice(&des(&padded[i * 7..i * 7 + 7], challenge));
    }
    out
}

/// NTOWFv2 over the upper-case user name and the target (domain).
pub(crate) fn v2_hash(nt_hash: &[u8; 16], username: &str, target: &str) -> [u8; 16] {
    hmac_md5(
        nt_hash,
        &[&utf16(&format!("{}{target}", username.to_uppercase()))],
    )
}

/// The LMv2 response: HMAC over the server and client challenges, then the
/// client challenge.
pub(crate) fn lmv2_response(v2: &[u8; 16], challenge: &[u8; 8], client: &[u8; 8]) -> [u8; 24] {
    let mut out = [0u8; 24];
    out[..16].copy_from_slice(&hmac_md5(v2, &[challenge, client]));
    out[16..].copy_from_slice(client);
    out
}

/// The NTLMv2 response: NTProofStr followed by the blob, with `time` in
/// 100 ns units since 1601.
pub(crate) fn ntlmv2_response(
    v2: &[u8; 16],
    challenge: &[u8; 8],
    client: &[u8; 8],
    time: u64,
    target_info: &[u8],
) -> Vec<u8> {
    let mut blob = Vec::with_capacity(32 + target_info.len());
    blob.extend_from_slice(&[1, 1, 0, 0, 0, 0, 0, 0]);
    blob.extend_from_slice(&time.to_le_bytes());
    blob.extend_from_slice(client);
    blob.extend_from_slice(&[0; 4]);
    blob.extend_from_slice(target_info);
    blob.extend_from_slice(&[0; 4]);
    let proof = hmac_md5(v2, &[challenge, &blob]);
    let mut out = proof.to_vec();
    out.extend_from_slice(&blob);
    out
}

/// What a Type 3 message needs besides the challenge.
pub(crate) struct Credentials<'a> {
    pub username: &'a str,
    pub password: &'a str,
    pub domain: &'a str,
    pub workstation: &'a str,
}

/// The `Authorization` value of the Type 3 (authenticate) message, with
/// the client challenge and time fixed for tests.
pub(crate) fn type3_with(
    type2: &Type2,
    creds: &Credentials<'_>,
    client: [u8; 8],
    time: u64,
) -> String {
    // Bruno passes the Domain field as entered, so an empty one is sent
    // and hashed empty (axios-ntlm uses the server's name only for none).
    let target = creds.domain;
    let v2 = type2.flags & NEGOTIATE_NTLM2_KEY != 0;
    let (lm, nt) = if v2 {
        let hash = v2_hash(&nt_hash(creds.password), creds.username, target);
        (
            lmv2_response(&hash, &type2.challenge, &client).to_vec(),
            ntlmv2_response(&hash, &type2.challenge, &client, time, &type2.target_info),
        )
    } else {
        (
            v1_response(&lm_hash(creds.password), &type2.challenge).to_vec(),
            v1_response(&nt_hash(creds.password), &type2.challenge).to_vec(),
        )
    };
    let header_len = if v2 { 64 } else { 52 };
    let mut header = Vec::with_capacity(header_len);
    header.extend_from_slice(SIGNATURE);
    header.extend_from_slice(&3u32.to_le_bytes());
    let mut data = Vec::new();
    let mut offset = header_len as u32;
    let fields = [
        lm,
        nt,
        type2.encode(target),
        type2.encode(creds.username),
        type2.encode(creds.workstation),
    ];
    for bytes in &fields {
        header.extend_from_slice(&(bytes.len() as u16).to_le_bytes());
        header.extend_from_slice(&(bytes.len() as u16).to_le_bytes());
        header.extend_from_slice(&offset.to_le_bytes());
        data.extend_from_slice(bytes);
        offset += bytes.len() as u32;
    }
    if v2 {
        // An empty session key, then the server's flags.
        header.extend_from_slice(&[0; 8]);
        header.extend_from_slice(&type2.flags.to_le_bytes());
    }
    header.extend_from_slice(&data);
    format!("NTLM {}", STANDARD.encode(header))
}

/// The Type 3 answer with a random client challenge and the current time.
pub(crate) fn type3(type2: &Type2, creds: &Credentials<'_>) -> String {
    let client: [u8; 8] = rand::random();
    let unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let time = (unix.as_millis() as u64 + 11_644_473_600_000) * 10_000;
    type3_with(type2, creds, client, time)
}

/// This computer's name, as Bruno's NTLM client sends it for the
/// workstation (Node's `os.hostname()`): `gethostname` on Unix, macOS
/// included, `COMPUTERNAME` on Windows, and empty when neither answers.
pub(crate) fn workstation() -> String {
    #[cfg(unix)]
    {
        let mut buf = [0u8; 256];
        // SAFETY: the buffer is writable for its whole length, and the
        // name is read only up to its NUL, which the last byte ensures.
        let ok = unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len() - 1) } == 0;
        if ok {
            let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
            return String::from_utf8_lossy(&buf[..end]).trim().to_owned();
        }
        String::new()
    }
    #[cfg(not(unix))]
    {
        std::env::var("COMPUTERNAME")
            .map(|name| name.trim().to_owned())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unhex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect()
    }

    fn hex(bytes: &[u8]) -> String {
        super::super::hex(bytes)
    }

    const CHALLENGE: [u8; 8] = [0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef];
    const CLIENT: [u8; 8] = [0xaa; 8];

    /// MS-NLMP §4.2.2: NTLM v1 authentication.
    #[test]
    fn ms_nlmp_v1_vectors() {
        assert_eq!(
            hex(&nt_hash("Password")),
            "a4f49c406510bdcab6824ee7c30fd852"
        );
        assert_eq!(
            hex(&lm_hash("Password")),
            "e52cac67419a9a224a3b108f3fa6cb6d"
        );
        assert_eq!(
            hex(&v1_response(&nt_hash("Password"), &CHALLENGE)),
            "67c43011f30298a2ad35ece64f16331c44bdbed927841f94"
        );
        assert_eq!(
            hex(&v1_response(&lm_hash("Password"), &CHALLENGE)),
            "98def7b87f88aa5dafe2df779688a172def11c7d5ccdef13"
        );
        // The empty password's well-known LM hash (a DES weak key).
        assert_eq!(hex(&lm_hash("")), "aad3b435b51404eeaad3b435b51404ee");
    }

    /// MS-NLMP §4.2.4: NTLM v2 authentication.
    #[test]
    fn ms_nlmp_v2_vectors() {
        let v2 = v2_hash(&nt_hash("Password"), "User", "Domain");
        assert_eq!(hex(&v2), "0c868a403bfd7a93a3001ef22ef02e3f");
        assert_eq!(
            hex(&lmv2_response(&v2, &CHALLENGE, &CLIENT)),
            "86c35097ac9cec102554764a57cccc19aaaaaaaaaaaaaaaa"
        );
        let info =
            unhex("02000c0044006f006d00610069006e0001000c0053006500720076006500720000000000");
        let response = ntlmv2_response(&v2, &CHALLENGE, &CLIENT, 0, &info);
        assert_eq!(hex(&response[..16]), "68cd0ab851e51c96aabc927bebef6a1c");
        assert_eq!(response.len(), 16 + 28 + info.len() + 4);
    }

    fn type2_message(flags: u32, target: &[u8], info: &[u8]) -> String {
        let mut buf = SIGNATURE.to_vec();
        buf.extend_from_slice(&2u32.to_le_bytes());
        let name_offset = 48u32;
        buf.extend_from_slice(&(target.len() as u16).to_le_bytes());
        buf.extend_from_slice(&(target.len() as u16).to_le_bytes());
        buf.extend_from_slice(&name_offset.to_le_bytes());
        buf.extend_from_slice(&flags.to_le_bytes());
        buf.extend_from_slice(&CHALLENGE);
        buf.extend_from_slice(&[0; 8]);
        buf.extend_from_slice(&(info.len() as u16).to_le_bytes());
        buf.extend_from_slice(&(info.len() as u16).to_le_bytes());
        buf.extend_from_slice(&(name_offset + target.len() as u32).to_le_bytes());
        buf.extend_from_slice(target);
        buf.extend_from_slice(info);
        format!("NTLM {}", STANDARD.encode(buf))
    }

    #[test]
    fn negotiate_and_authenticate_messages() {
        let t1 = STANDARD.decode(&type1("WS", "DOM")[5..]).unwrap();
        assert_eq!(&t1[..8], SIGNATURE);
        assert_eq!(u32_at(&t1, 12).unwrap(), 0x0008_8206);
        assert_eq!(&t1[32..], b"DOMWS");
        assert_eq!(u32_at(&t1, 20).unwrap(), 32);
        assert_eq!(u32_at(&t1, 28).unwrap(), 35);
        let empty = STANDARD.decode(&type1("", "")[5..]).unwrap();
        assert_eq!(empty.len(), 32);

        let info = unhex("02000c0044006f006d00610069006e000000000000");
        let flags = NEGOTIATE_NTLM2_KEY | NEGOTIATE_TARGET_INFO | 0x01;
        let header = type2_message(flags, &utf16("Domain"), &info);
        let t2 = decode_type2(&header).unwrap();
        assert_eq!(t2.target_info, info);
        assert_eq!(t2.challenge, CHALLENGE);
        let creds = Credentials {
            username: "User",
            password: "Password",
            domain: "Domain",
            workstation: "COMPUTER",
        };
        let t3 = STANDARD
            .decode(&type3_with(&t2, &creds, CLIENT, 0)[5..])
            .unwrap();
        assert_eq!(u32_at(&t3, 8).unwrap(), 3);
        // LMv2 at the first data offset (64), as in MS-NLMP.
        assert_eq!(u32_at(&t3, 16).unwrap(), 64);
        assert_eq!(
            hex(&t3[64..88]),
            "86c35097ac9cec102554764a57cccc19aaaaaaaaaaaaaaaa"
        );
        assert_eq!(u32_at(&t3, 60).unwrap(), flags);
        let user_len = u16_at(&t3, 36).unwrap() as usize;
        let user_at = u32_at(&t3, 40).unwrap() as usize;
        assert_eq!(&t3[user_at..user_at + user_len], utf16("User").as_slice());

        // Without the NTLM2 key the v1 responses are sent, OEM-encoded.
        let v1 = decode_type2(&type2_message(NEGOTIATE_OEM, b"DOM", &[])).unwrap();
        let t3 = STANDARD
            .decode(&type3_with(&v1, &creds, CLIENT, 0)[5..])
            .unwrap();
        assert_eq!(u32_at(&t3, 16).unwrap(), 52);
        assert_eq!(
            hex(&t3[76..100]),
            "67c43011f30298a2ad35ece64f16331c44bdbed927841f94"
        );
        assert!(t3.ends_with(b"DomainUserCOMPUTER"));
        assert!(decode_type2("NTLM").is_none());
        assert!(decode_type2("Negotiate abc").is_none());
    }
}
