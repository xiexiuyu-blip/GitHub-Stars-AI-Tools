use super::*;

const HOSTS: [&str; 4] = [
    "api.github.com",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

#[test]
fn mixed_tun_answers_build_direct_clients_in_both_orders() {
    let fake = "198.18.1.2:443".parse().unwrap();
    let reserved = "[2001:2::1234]:443".parse().unwrap();
    tauri::async_runtime::block_on(async {
        for host in HOSTS {
            for answers in [[fake, reserved], [reserved, fake]] {
                assert!(
                    route(host, None, || async { Ok(answers.to_vec()) })
                        .await
                        .is_ok(),
                    "{host} {answers:?}"
                );
            }
        }
    });
}

#[test]
fn pins_only_permitted_addresses_without_changing_their_order() {
    let fake = "198.19.1.2:443".parse().unwrap();
    let reserved = "[2001:2::42]:443".parse().unwrap();
    let v4 = "1.1.1.1:443".parse().unwrap();
    let v6 = "[2606:4700:4700::1111]:443".parse().unwrap();
    for host in HOSTS {
        for answers in [[fake, reserved], [reserved, fake]] {
            assert_eq!(direct_addresses(host, answers.to_vec()).unwrap(), [fake]);
        }
        let mut answers = vec![v6, reserved, fake, v4];
        for blocked in [
            "127.0.0.1:443",
            "10.0.0.1:443",
            "192.168.1.1:443",
            "169.254.1.2:443",
            "[::1]:443",
            "[fc00::1]:443",
            "[fe80::1]:443",
            "[::ffff:198.18.1.2]:443",
            "[2001:db8::1]:443",
            "[2002::1]:443",
        ] {
            answers.push(blocked.parse().unwrap());
        }
        assert_eq!(direct_addresses(host, answers).unwrap(), [v6, fake, v4]);
    }
}

#[test]
fn reject_empty_or_unusable_answers_and_check_raw_limits() {
    let host = "github.com";
    let fake = "198.18.1.2:443".parse().unwrap();
    let reserved = "[2001:2::1]:443".parse().unwrap();
    let mut answers = vec![reserved; 31];
    answers.push(fake);
    assert_eq!(direct_addresses(host, answers.clone()).unwrap(), [fake]);
    answers.push(reserved);
    tauri::async_runtime::block_on(async {
        for rejected in [
            vec![],
            vec![reserved],
            vec![reserved, "127.0.0.1:443".parse().unwrap()],
            vec![fake, "198.19.1.3:80".parse().unwrap()],
            vec!["1.1.1.1:8443".parse().unwrap(), fake],
            answers,
        ] {
            assert!(route(host, None, || async { Ok(rejected) }).await.is_err());
        }
    });
    assert!(direct_addresses("github.com.example.invalid", vec![fake]).is_err());
}
