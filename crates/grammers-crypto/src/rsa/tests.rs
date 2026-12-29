use super::*;
use crate::hex;

#[test]
fn test_rsa_encryption() {
    let key = Key::new("25342889448840415564971689590713473206898847759084779052582026594546022463853940585885215951168491965708222649399180603818074200620463776135424884632162512403163793083921641631564740959529419359595852941166848940585952337613333022396096584117954892216031229237302943701877588456738335398602461675225081791820393153757504952636234951323237820036543581047826906120927972487366805292115792231423684261262330394324750785450942589751755390156647751460719351439969059949569615302809050721500330239005077889855323917509948255722081644689442127297605422579707142646660768825302832201908302295573257427896031830742328565032949", "65537").unwrap();
    let result = encrypt_hashed(
        &hex::from_hex("955ff5a9081a8e635f5743de9b00000004453dc27100000004622f1fcb000000f7a81627bbf511fa4afef71e94a0937474586c1add9198dda81a5df8393871c8293623c5fb968894af1be7dfe9c7be813f9307789242fd0cb0c16a5cb39a8d3e"),
        &key,
        hex::from_hex("12270000635593b03fee033d0672f9afddf9124de9e77df6251806cba93482e4c9e6e06e7d44e4c4baae821aff91af44789689faaee9bdfc7b2df8c08709afe57396c4638ceaa0dc30114f82447e81d3b53edc423b32660c43a5b8ad057b64500000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000007dada0920c4973913229e0f881aec7b9db0c392d34f52fb0995ea493ecb4c09d").as_slice().try_into().unwrap(),
    );
    assert_eq!(
        result,
        hex::from_hex(
            "b610642a828b4a61fe32931815cae318d311660580f1e0df768f3140f4d37dfcfcac0c2870318de4ff2d2e0e9669bcfdc0bad06cadb1b59d9726b427368a9c7b4fc0d5e7b2e99fc571968705c03acf5341fd7021bef653fa77b3776ae430e366fc46d232459ebe128b08d80e049ae579a48b56ca93b520709468587c81af96666046e9ea85091d729e921e8d8a36f57b27644052dae7387c7f4131701d59cda75251dac66c94276280ef950d3c44c21e5a2454f7da7a6818cf23ae9c490b72b2170d7cbc24f8a93db739d76f2d241c78b80123faaff3e664f074d6375d794dbf2800a0b5bb48d54eceafedfb355bfbebd287d9023264e3b53627888250787a9e"
        )
    );
}

#[test]
fn key_new_rejects_invalid_and_production_key_vector_matches() {
    assert!(Key::new("not-a-number", "65537").is_none());
    assert!(Key::new("12345", "bad-exp").is_none());

    let prod_key = Key::new(
        "29379598170669337022986177149456128565388431120058863768162556424047512191330847455146576344487764408661701890505066208632169112269581063774293102577308490531282748465986139880977280302242772832972539403531316010870401287642763009136156734339538042419388722777357134487746169093539093850251243897188928735903389451772730245253062963384108812842079887538976360465290946139638691491496062099570836476454855996319192747663615955633778034897140982517446405334423701359108810182097749467210509584293428076654573384828809574217079944388301239431309115013843331317877374435868468779972014486325557807783825502498215169806323",
        "65537",
    )
    .unwrap();
    let random = [0x33u8; 224];
    let out = encrypt_hashed(b"hello mtproto", &prod_key, &random);
    assert_eq!(out.len(), 256);
    assert_eq!(out, encrypt_hashed(b"hello mtproto", &prod_key, &random));
}

/// Telegram's production key, in the format of its documentation.
const PRODUCTION_PEM: &str = "\
-----BEGIN RSA PUBLIC KEY-----
MIIBCgKCAQEA6LszBcC1LGzyr992NzE0ieY+BSaOW622Aa9Bd4ZHLl+TuFQ4lo4g
5nKaMBwK/BIb9xUfg0Q29/2mgIR6Zr9krM7HjuIcCzFvDtr+L0GQjae9H0pRB2OO
62cECs5HKhT5DZ98K33vmWiLowc621dQuwKWSQKjWf50XYFw42h21P2KXUGyp2y/
+aEyZ+uVgLLQbRA1dEjSDZ2iGRy12Mk5gpYc397aYp438fsJoHIgJ2lgMv5h7WY9
t6N/byY9Nw9p21Og3AoXSL2q/2IJ1WRUhebgAdGVMlV1fkuOQoEzR7EdpqtQD9Cs
5+bfo3Nhmcyvk5ftB0WkJ9z6bNZ7yxrP8wIDAQAB
-----END RSA PUBLIC KEY-----
";

const PKCS1_PEM: &str = "\
-----BEGIN RSA PUBLIC KEY-----
MIIBCgKCAQEAzeFcQCp6DkDyKdM6t36hojo6ZKyHWimLcVzINfFlqkK34ZE47CX2
hN51wKu9OLc3MWIbzM/lc1HfJ5t1EkAYbHbrewrouf4RcCmvNwCh6EXTl3ed88Ei
MdanOBMD9sQQ5c5b7L+l+5dgQ8TaY06MYP8zJaBz20AHAKw1dCLUOowea59XpBof
l3y4Jb4wGYs0zItNRAYiVYXkT2/iNfoWMRf4cLOnvH35UH5T66zsmvy9oB6JejNQ
jviNFowoGVbMFzvXCaLXK7iwxMt7ZcX4CiTST6y5w/EJlp3n45/sqbpmmTD4uyDo
QVJlMMN6PSFzfm0cT1ourZ4Hf+6uIH5bqwIDAQAB
-----END RSA PUBLIC KEY-----
";

/// The same key as [`PKCS1_PEM`].
const SPKI_PEM: &str = "\
-----BEGIN PUBLIC KEY-----
MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAzeFcQCp6DkDyKdM6t36h
ojo6ZKyHWimLcVzINfFlqkK34ZE47CX2hN51wKu9OLc3MWIbzM/lc1HfJ5t1EkAY
bHbrewrouf4RcCmvNwCh6EXTl3ed88EiMdanOBMD9sQQ5c5b7L+l+5dgQ8TaY06M
YP8zJaBz20AHAKw1dCLUOowea59XpBofl3y4Jb4wGYs0zItNRAYiVYXkT2/iNfoW
MRf4cLOnvH35UH5T66zsmvy9oB6JejNQjviNFowoGVbMFzvXCaLXK7iwxMt7ZcX4
CiTST6y5w/EJlp3n45/sqbpmmTD4uyDoQVJlMMN6PSFzfm0cT1ourZ4Hf+6uIH5b
qwIDAQAB
-----END PUBLIC KEY-----
";

#[test]
fn pem_keys_are_parsed_in_both_formats() {
    assert_eq!(
        Key::from_pem(PRODUCTION_PEM).unwrap().fingerprint(),
        -3414540481677951611
    );

    let pkcs1 = Key::from_pem(PKCS1_PEM).unwrap();
    let spki = Key::from_pem(SPKI_PEM).unwrap();
    assert_eq!(pkcs1.n, spki.n);
    assert_eq!(pkcs1.e, U2048::from_u32(65537));
    assert_eq!(pkcs1.e, spki.e);

    // Without line breaks, as in JSON or after removing them.
    let line = PKCS1_PEM.replace('\n', "");
    assert_eq!(Key::from_pem(&line).unwrap().n, pkcs1.n);
}

#[test]
fn invalid_pem_keys_are_rejected() {
    const SMALL: &str = "-----BEGIN RSA PUBLIC KEY-----\
        MIGJAoGBAMEXM3l3nS5CCv9KG9NJJFFNf82GaPlUX2au6lBzEeR335pcyTI6YuUi\
        2UIotrFWPaeL+M8H+/NXn5PVZrQj+lJ+apOAbL70RVcoSLM8OXmpqDoauPo/DAUu\
        b3kYWERonDNn6qzLLxUQ7s6/yg1iE2sg0kP9FlCSbc2O9QIh6FT1AgMBAAE=\
        -----END RSA PUBLIC KEY-----";
    for pem in ["", "-----BEGIN RSA PUBLIC KEY-----", "key", SMALL] {
        assert!(Key::from_pem(pem).is_none(), "{pem}");
    }
    // The labels are for different contents.
    assert!(Key::from_pem(&PKCS1_PEM.replace("RSA PUBLIC", "PUBLIC")).is_none());
    assert!(Key::from_pem(&SPKI_PEM.replace("PUBLIC", "RSA PUBLIC")).is_none());

    // The network decides what's in them, so anything has to be handled.
    for pem in [PKCS1_PEM, SPKI_PEM] {
        let begin = pem.find('\n').unwrap() + 1;
        let end = pem.rfind("-----END").unwrap();
        for cut in begin..end - 4 {
            assert!(Key::from_pem(&format!("{}{}", &pem[..cut], &pem[end..])).is_none());
        }
        for at in begin..end {
            for other in ["A", "/", "\u{e9}", "-"] {
                let _ = Key::from_pem(&format!("{}{other}{}", &pem[..at], &pem[at + 1..]));
            }
        }
    }
}
