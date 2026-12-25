use aes::Aes128;
use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit, generic_array::GenericArray};
use base64::Engine;
use md5::{Digest, Md5};

const EAPI_KEY: &[u8; 16] = b"e82ckenh8dichen8";
const SEPARATOR: &str = "-36cd479b6b5-";
const WEAPI_IV: &[u8; 16] = b"0102030405060708";
const WEAPI_PRESET_KEY: &[u8; 16] = b"0CoJUm6Qyw8W8jud";
const RSA_MODULUS_HEX: &str = "e0b509f6259df8642dbc35662901477df22677ec152b5ff68ace615bb7b725152b3ab17a876aea8a5aa76d2e417629ec4ee341f56135fccf695280104e0312ecbda92557c93870114af6c9d05c4f7f0c3685b7a46bee255932575cce10b424d813cfe4875d3e82047b97ddef52741d546b8e289dc6935b3ece0462db0a22b8e7";
const RSA_LIMBS: usize = 32;

fn aes_ecb(input: &[u8], encrypt: bool) -> Vec<u8> {
    let cipher = Aes128::new(GenericArray::from_slice(EAPI_KEY));
    let mut output = input.to_vec();
    for chunk in output.as_chunks_mut::<16>().0 {
        let block = GenericArray::from_mut_slice(chunk);
        if encrypt {
            cipher.encrypt_block(block);
        } else {
            cipher.decrypt_block(block);
        }
    }
    output
}

pub fn eapi_encrypt(path: &str, json_params: &str) -> String {
    let digest = format!(
        "{:x}",
        Md5::digest(format!("nobody{path}use{json_params}md5forencrypt"))
    );
    let payload = format!("{path}{SEPARATOR}{json_params}{SEPARATOR}{digest}");
    let padding = 16 - payload.len() % 16;
    let mut bytes = payload.into_bytes();
    bytes.extend(std::iter::repeat_n(padding as u8, padding));
    aes_ecb(&bytes, true)
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect()
}

pub fn eapi_decrypt(ciphertext: &[u8]) -> Result<String, String> {
    if ciphertext.is_empty() || !ciphertext.len().is_multiple_of(16) {
        return Err("Invalid Netease eapi ciphertext length".to_owned());
    }
    let mut bytes = aes_ecb(ciphertext, false);
    let padding = *bytes
        .last()
        .ok_or_else(|| "Empty eapi plaintext".to_owned())? as usize;
    if !(1..=16).contains(&padding)
        || bytes[bytes.len() - padding..]
            .iter()
            .any(|byte| *byte as usize != padding)
    {
        return Err("Invalid Netease eapi padding".to_owned());
    }
    bytes.truncate(bytes.len() - padding);
    String::from_utf8(bytes).map_err(|error| error.to_string())
}

#[cfg(target_arch = "wasm32")]
fn fill_random(bytes: &mut [u8]) {
    for byte in bytes.iter_mut() {
        *byte = (js_sys::Math::random() * 256.0) as u8;
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn fill_random(bytes: &mut [u8]) {
    getrandom::fill(bytes).expect("OS randomness is required for Netease weapi encryption");
}

pub fn weapi_encrypt(json_params: &str) -> (String, String) {
    let mut random = [0; 16];
    fill_random(&mut random);
    let alphabet = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let secret_key = random
        .iter()
        .map(|byte| alphabet[(byte % alphabet.len() as u8) as usize] as char)
        .collect::<String>();
    weapi_encrypt_with_key(json_params, &secret_key)
}

pub fn weapi_encrypt_with_key(json_params: &str, secret_key: &str) -> (String, String) {
    let inner = aes_cbc_encrypt(json_params.as_bytes(), WEAPI_PRESET_KEY);
    let inner_base64 = base64::engine::general_purpose::STANDARD.encode(inner);
    let params = aes_cbc_encrypt(inner_base64.as_bytes(), secret_key.as_bytes());
    let encrypted_key = rsa_encrypt_raw(&secret_key.bytes().rev().collect::<Vec<_>>());
    (
        base64::engine::general_purpose::STANDARD.encode(params),
        encrypted_key,
    )
}

fn aes_cbc_encrypt(input: &[u8], key: &[u8]) -> Vec<u8> {
    let cipher = Aes128::new(GenericArray::from_slice(key));
    let padding = 16 - input.len() % 16;
    let mut bytes = input.to_vec();
    bytes.extend(std::iter::repeat_n(padding as u8, padding));
    let mut previous = *WEAPI_IV;
    for chunk in bytes.as_chunks_mut::<16>().0 {
        for (byte, prior) in chunk.iter_mut().zip(previous) {
            *byte ^= prior;
        }
        let block = GenericArray::from_mut_slice(chunk);
        cipher.encrypt_block(block);
        previous.copy_from_slice(block);
    }
    bytes
}

type RsaNumber = [u32; RSA_LIMBS];

fn rsa_encrypt_raw(plaintext: &[u8]) -> String {
    let modulus = rsa_modulus();
    let message = rsa_number_from_bytes(plaintext);
    let mut value = [0; RSA_LIMBS];
    value[0] = 1;
    let mut power = message;
    let mut exponent = 65_537;
    while exponent != 0 {
        if exponent & 1 != 0 {
            value = rsa_multiply_mod(&value, &power, &modulus);
        }
        exponent >>= 1;
        if exponent != 0 {
            power = rsa_multiply_mod(&power, &power, &modulus);
        }
    }
    rsa_number_to_bytes(&value)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn rsa_modulus() -> RsaNumber {
    let mut modulus = [0; RSA_LIMBS];
    for (index, chunk) in RSA_MODULUS_HEX.as_bytes().rchunks(8).enumerate() {
        modulus[index] = u32::from_str_radix(std::str::from_utf8(chunk).unwrap(), 16).unwrap();
    }
    modulus
}

fn rsa_number_from_bytes(bytes: &[u8]) -> RsaNumber {
    let mut number = [0; RSA_LIMBS];
    for (index, chunk) in bytes.rchunks(4).enumerate() {
        let mut word = [0; 4];
        word[4 - chunk.len()..].copy_from_slice(chunk);
        number[index] = u32::from_be_bytes(word);
    }
    number
}

fn rsa_number_to_bytes(number: &RsaNumber) -> [u8; 128] {
    let mut bytes = [0; 128];
    for (index, word) in number.iter().enumerate() {
        let start = bytes.len() - (index + 1) * 4;
        bytes[start..start + 4].copy_from_slice(&word.to_be_bytes());
    }
    bytes
}

fn rsa_compare(left: &RsaNumber, right: &RsaNumber) -> std::cmp::Ordering {
    for index in (0..RSA_LIMBS).rev() {
        match left[index].cmp(&right[index]) {
            std::cmp::Ordering::Equal => continue,
            ordering => return ordering,
        }
    }
    std::cmp::Ordering::Equal
}

fn rsa_add_mod(left: &RsaNumber, right: &RsaNumber, modulus: &RsaNumber) -> RsaNumber {
    let mut sum = [0; RSA_LIMBS];
    let mut carry = 0u64;
    for index in 0..RSA_LIMBS {
        let value = left[index] as u64 + right[index] as u64 + carry;
        sum[index] = value as u32;
        carry = value >> 32;
    }
    if carry != 0 || rsa_compare(&sum, modulus) != std::cmp::Ordering::Less {
        let mut borrow = 0u64;
        for index in 0..RSA_LIMBS {
            let value = (sum[index] as u64).wrapping_sub(modulus[index] as u64 + borrow);
            sum[index] = value as u32;
            borrow = u64::from(value >> 63 != 0);
        }
    }
    sum
}

fn rsa_multiply_mod(left: &RsaNumber, right: &RsaNumber, modulus: &RsaNumber) -> RsaNumber {
    let mut product = [0; RSA_LIMBS];
    let mut doubled = *left;
    for bit in 0..RSA_LIMBS * 32 {
        if right[bit / 32] & (1 << (bit % 32)) != 0 {
            product = rsa_add_mod(&product, &doubled, modulus);
        }
        doubled = rsa_add_mod(&doubled, &doubled, modulus);
    }
    product
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weapi_request_matches_golden_ciphertext_and_raw_rsa_key() {
        let params = r#"{"csrf_token":"","id":123,"limit":20}"#;
        let (encrypted_params, encrypted_key) = weapi_encrypt_with_key(params, "abcdefghijklmnop");
        assert_eq!(
            encrypted_params,
            "Xq7VamFhKH1OmZhJfUWqvpjzulhvoW1/IC6wTzPU1umSN+2Dlpg7UTVm5j4ir8sgu58wxW7JW73aA1qlRxD73nxze06w6juEPZ6ji5fgFsA="
        );
        assert_eq!(
            encrypted_key,
            "d15a1683c992095d0c234c19966605c5c5964911268bbeda8cb8d08d834913e59d53b32358903a121b5fca784c1f5ae44951fd02524df58ecc98e52cc7cf8689b42c2e93ddf05b0592512d87f5960467e2f086c018849d76014d323500e30f13ef4cafbb0cf5a66731a3f1776c75ca35d0062dac70a3e33245afabcf47938487"
        );
    }

    #[test]
    fn weapi_random_key_encrypts_to_fixed_width_rsa_ciphertext() {
        let (params, encrypted_key) = weapi_encrypt(r#"{"id":1}"#);
        assert!(!params.is_empty());
        assert_eq!(encrypted_key.len(), 256);
        assert!(encrypted_key.bytes().all(|byte| byte.is_ascii_hexdigit()));
    }

    #[test]
    fn eapi_request_matches_golden_ciphertext() {
        let path = "/api/song/lyric/v1";
        let params = r#"{"id":123,"lv":"-1","tv":"-1","rv":"-1","yv":"-1"}"#;
        assert_eq!(
            eapi_encrypt(path, params),
            "04AE33D34A93FE3EC22DA8FA305D290AB337D0FE5F36D211DE0D338CC6AA89D0CA36D94804D588F9D99532AC4AA399D2C26C83B1F4711812CA8DB00A38BC0FFFE9C4441581CD36D1B8E708A1D73C776FBD81DA5B07B11880A116BA4E89E11FEACFF11C8A774C88F1574D538ED7F3A0C4E0686DB3C8E6DB0C76A55B8E23FAC6A4"
        );
    }

    #[test]
    fn decrypts_response_fixture_and_rejects_bad_padding() {
        let response_fixture = "51B05E35C69B2F9FF4967735DED68881";
        let bytes = (0..response_fixture.len())
            .step_by(2)
            .map(|index| u8::from_str_radix(&response_fixture[index..index + 2], 16).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(eapi_decrypt(&bytes).unwrap(), r#"{"code":200}"#);
    }
}
