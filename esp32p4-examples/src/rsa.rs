//! RSA accelerator against known-answer vectors, then timings.
//!
//! Every expectation came from the host's `pow()` and integer arithmetic, so the
//! board is compared against an independent implementation:
//!
//! | Case | Covers |
//! |------|--------|
//! | modexp, 1024-bit, `e = 65537` | a public-key operation |
//! | modexp, 2048-bit, full-size exponent | the shape of a private-key operation |
//! | modexp, 4096-bit | the block's widest operands (128 words) |
//! | modular multiplication, 2048-bit | the Montgomery path without an exponent |
//! | multiplication, 1024 × 1024 | the plain path, result twice as long |
//!
//! The moduli are `2^n - 109`, `2^n - 159` and `2^n - 159` (all odd, which is
//! what Montgomery needs); the bases and exponents are `random.getrandbits`
//! with the seed `20261204`.
//!
//! ```text
//! cargo run --release --bin rsa
//! ```

#![no_std]
#![no_main]

#[cfg(feature = "defmt-rtt")]
use defmt_rtt as _;
#[cfg(feature = "defmt")]
defmt::timestamp!("{=u64:us}", esp32p4_hal::delay::micros());

use core::fmt::Write;

use esp32p4_hal::clock::ClockTree;
use esp32p4_hal::delay;
use esp32p4_hal::efuse::Efuse;
use esp32p4_hal::machine_timer::MachineTimer;
use esp32p4_hal::main;
use esp32p4_hal::pac::Peripherals;
use esp32p4_hal::rsa::{MAX_WORDS, Rsa};
use esp32p4_hal::usb_serial_jtag::UsbSerialJtag;

/// Which operation a case exercises.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Op {
    ExpMod,
    ModMult,
    Mult,
}

/// One known-answer vector.
struct Case {
    name: &'static str,
    op: Op,
    x: &'static str,
    y: &'static str,
    m: &'static str,
    z: &'static str,
}

const CASES: [Case; 5] = [
    Case {
        name: "modexp 1024 (e=65537)",
        op: Op::ExpMod,
        x: "f02891c9b0ecd31fe4ff5cd52e6064425f3d5012f8a8802f97cf927fe49ba9ed1376fc15a0aa01205f27112a0563b46be15dd35f55dc1ef1a484f1748d2ab5402d0705275f3f9a0c34262e598f6d470dd57b64f787280717fd9ca09719a06ba02c21a4b6c51a19903440b0841534f73a5a486531020173e07d81d544bb08d0dd",
        y: "10001",
        m: "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff93",
        z: "734501649b729e309ee2b953c2690161f08e2179486b11ca5c2fdefd8ee4157fcdd20c94d56b15124041c87701a572bb8a44bac0311d02c86631aeb471e49233613be28965863aafc0cf20beb0074f3614776633543c034ac03782cfe476a81299b94326d8a76c8ea6f7b77715265b89b73fbd5cbe9673d826ff7d09d36bea3a",
    },
    Case {
        name: "modexp 2048",
        op: Op::ExpMod,
        x: "fedc7b332e3904b15aa819b8d2114dbb3ba2b94abfa4fc06eccd3f2800446cf0c4298b58ecb24e7e28205af37c9a6a919d24fbdc47af4800a55c08b77b4582383ae35e333df8078a7320887f0d8fa442117bd4e6c6d836a7b0099b6a03e6cc1821edafa6388b6bc5c5a6eeeffa50595d8ac606ad9b6f2b1633cee0b6631418043005169796f26acb935e320b435354c1fc13609af52b1617d9604d41eed966b00463893efc6ae0e51405dc3a332b333cb5755b6f92b043d30b8670cc7fc5fb8e29aaf9b1c8f1b0e4449c96c4e47be0224bfa882290acc7a900a1c69e323b0ef96625029af578d8ed8d43c942802afab277a35c3a021be31f96f6ebf160890d93",
        y: "f6b2f035f152a822cd9c269474c3645c49b7d6184f93128757a19ff2625c245a82d424a91cc248756aac44fe0c4a57332f8fa4ffcd0633122ada129f3ec8d3fa4787675c685fe4a13e23d41d9340198f8efd03374559f614698036be355ca022e37ac6e83a46eea5d25a061146d6a8b2062277103c859b1e8282e5e194b3b8c48ed67cd1a5f5e1ca9449ac51d724c015bcbb4426db2283c54f1cba7b79bbcb920d6ba23fa09cf0fa2300957faed4914fed59bd3a9fda995ea1917604ffbf5b87aa59b064e6d3b0775bfbbd2a1924fb8a974ca429ae9311320918d60b1f6a71e8d4b6d94ff23e31c2ad643c243d66a0c82f88b732d761ae0f547289de824e5a3f",
        m: "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff61",
        z: "b1a32fd9ed947fd7e5cf0c94583b7405ddb114ba4aebd7292f1c5139681c9bdfd4035e3e360c93f51ea6ea35fda0f3031cfcf74c2025737fd8233f298208470ee4c59dd72e4f7f90a5b8cff98063e830b2c58344551d8d65851df2f0f3643b697573287ada835e186c363cf9e8d575ca303dafcabf15e729a026659e9ec29d843d6e7866f5f2d75a71a233a48e306500dd41c0711a34c07b0a2e2615349cc84c026ffdfb9e50af034e89ddb137c6416b22d168cdc0fb733e824889f8159561850669324e28d43cf947ac10a198c3894072c2d7c371edbcc463679256799089e3619868faedaadb7f267e0f7dca5e3ac300aac8862d9f8ec4dba559743849e014",
    },
    Case {
        name: "modexp 4096",
        op: Op::ExpMod,
        x: "db93b273161456e30d8eb2951ab66562afd58e3c42ec4d19fc29b0f594a83042131b979fcb930958046f504ceb968649bfd494214cfa6185788d4157a1397e46b8cb323bfb6eabad7bec1fe2b97f6646f5c9d6d8730a2fbe61d53ee2421433bfbd420de7e7d9db6e087e070ec4d941cf4c020c733906e1391f8102feb2266cd00f60d266852abb421745b8858604c074b102c37e070e3d1bf500628d94d7c45c7eeec9bdb821fd075193f27a6d1d10bc3acf40c30a6ce235ce864f041d9efd158cc3f23e28d4b113dff194ce9eccd2a93106812a773fb76663d5c813037f4359c119acc3df5e35f8579e34fdd39fcf73698ed15f13066c8be2a82da3d5ce92ac37497f0a5a4fc6468f72ee267f4af87a3681603dc318291585bf059e057a4bd1fbb83372ad2f683372067a052ae0238da27a41a9a5fb7cb538fa4fb3e1c69d94ab1fed62cb94d518e92e4a1be620c7e24f8d1501c5e5e60ea734f2da25d836061028ba7650c482ad028baac2d52383f5a3c7e13d9ee277e26bb8c842d3ebf5b55381f8079ebf138a7ede13b813856565f6117d47f5eead8fe89fb1e659a22955e912e714b97474ff6c57bfe8bfe79136afc2067170cfe7ab6b8cb00840ab657b6e3c7fa95ba41b6fb9e67eff61eafdc069c6c22f8fb3ed8019cd8eaba16497b3af1924501352e5469f33f63df0b7eb1cf23fc809c5daa6a8c0b4d141a68e2b29",
        y: "ca0f434720630db915c96938597e354aa17cda02576d0dc3220bd8af2100f0e4d7fe21c53716a142a395de54997784fcb5cb659c828b05b1e3710896dede99a3cfaecd4735792573f6d9421b9b073359d3e1676fc1f7f57d3dfe506ce830c3f9331364aa0a754e92e5e08782456a930dcf67189f5f5df0bfd6f24b9a5f22e978cc259ead061f984088ea768596deaf1cb18d2a9478b70025c2b31f8c92167f9759a24345c2cd2e96c6b4dfc78a514bf8f29574220eafce96da4a7aff6785c4736782d6641590f04cec63092ec88103f5c4e9ddc6c048214255c791fc117ece6e50efcd10dff828dac60867fae5b671100b1629c9ab0f0ecd5a252498d1ac845e839f85efa84b8118b63df3f4dea04c7968ba49aabba8fbcdce3113ad6484e68af9f5e95c77765de9b5048c5bb228ce85f40d303876e03ff946b399d4882c03245a6bac302687137cdd0a32d7bde59f78e814f05400762e13f21200a71135e87c4e373d08b821a635cbacbb2115440e78cf11263c0d97a35a0ae1f8ed10a5834247bdb6d3946d2dc50b75b4e3b370dc0832e6a6e9fcee9ab37bbf30c38bfc610b09fff1694172fb3078499b92858f71f891ca133f6172cc3991d38f016c254adcaa2310eb0650b8b6ad4f627d92f88a6790e3fe20443698882dcef153a18d72bc2657804c5b165c4f54800f3acc4af0c339fc4d32b0eee0f6d469ef10423d2695",
        m: "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff61",
        z: "4e6cf9de5fba8051293d3e48e737b6d7d5bc10f609c54d660e4b32a3ac34479e06aa370a99bb58d063c853900b500cfbad636505b6b5f92c8bb6a15749749e5c77001c83b19b8be1450cce2ba59fbfbac670503beb9b436f30ad29c9dcfb0cc3e555143bddc183198286b31dde4f43b3ffa5bfb5b5f785863c4cfdde7300192d396057eae1b0c551563ec91af0046a4cc1cf4431830a7e9355b1442eb8bef1a0a5c1b5812959abc5ac6523075d5b7a4afb06bcaaf740e9ed4fa380b08ea17d591735cb27e3125a3da9279941fe93d877012f0551164522e0b0a0a957d6594e87ecd1af5ba67ca10826183d8f80699ea91d50ad779365f5c84c104e6996c5b395fe6b9451b34f75e08d6aee1512ad7c1beb266c9e273682d6f10b0a732cd6d7af3a5202e1bae93e2c2776fc4ca13f8efa6459812f0732cdb48cd710b79d7942e0737f3aa7b139faaa8d72f42f3612acaed9ddb0800913fdf01ba3f6732bfd01b7a1e9ce330562b2b139ffabec5acd9281642122b5fb0b4933400043ad8f5e48d14d3e4c62ff43dff12cb0fe3bbd3c149fa62bdaaad2aa4601dbe6814b7ba3e295f7d7ef7f68a497504866e140b13509ad832631c3dbb40331a8848fe31a27a813ec197759c75de69c9b2652fd0c5cd53af6f1060efacc22493b4b788d099ba7c8a1e4bfdfece8f946ea61595f6b293f51648593aba55ee2d7b8c163f175abaed",
    },
    Case {
        name: "modmult 2048",
        op: Op::ModMult,
        x: "fedc7b332e3904b15aa819b8d2114dbb3ba2b94abfa4fc06eccd3f2800446cf0c4298b58ecb24e7e28205af37c9a6a919d24fbdc47af4800a55c08b77b4582383ae35e333df8078a7320887f0d8fa442117bd4e6c6d836a7b0099b6a03e6cc1821edafa6388b6bc5c5a6eeeffa50595d8ac606ad9b6f2b1633cee0b6631418043005169796f26acb935e320b435354c1fc13609af52b1617d9604d41eed966b00463893efc6ae0e51405dc3a332b333cb5755b6f92b043d30b8670cc7fc5fb8e29aaf9b1c8f1b0e4449c96c4e47be0224bfa882290acc7a900a1c69e323b0ef96625029af578d8ed8d43c942802afab277a35c3a021be31f96f6ebf160890d93",
        y: "f6b2f035f152a822cd9c269474c3645c49b7d6184f93128757a19ff2625c245a82d424a91cc248756aac44fe0c4a57332f8fa4ffcd0633122ada129f3ec8d3fa4787675c685fe4a13e23d41d9340198f8efd03374559f614698036be355ca022e37ac6e83a46eea5d25a061146d6a8b2062277103c859b1e8282e5e194b3b8c48ed67cd1a5f5e1ca9449ac51d724c015bcbb4426db2283c54f1cba7b79bbcb920d6ba23fa09cf0fa2300957faed4914fed59bd3a9fda995ea1917604ffbf5b87aa59b064e6d3b0775bfbbd2a1924fb8a974ca429ae9311320918d60b1f6a71e8d4b6d94ff23e31c2ad643c243d66a0c82f88b732d761ae0f547289de824e5a3f",
        m: "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff61",
        z: "a0605fa146265aca33225867847f754d5d8bd2fa66a8d2a88d0b31ea2e228be90b7f5362529f575733594a82583ab94d8306a3cc11ac59dcfcff7a055cd40a81dd38aa0eb9e4fab5e7873322f8dacecffcfdf0a6331781b1478cf478311b1bd03e9f0913c930eaa3e0b4c9d2e272c0c22dda9362ea10da2ce99a8d15d0fa2a566ef751fb6aae780a0b26d382a26c0411926c4bf991dae4675928de8ff44ff3f3ec029ca2baab08ce63feae49a02fce4d0f5d96c810a858250592eeb1c2fbda89ce30728b5434e2be60d30853dde7f03d821aa233fe7d631670938e5e930c2671f0fe4b138a66d28c87a37d22686bc6be52c184e97660225c81c59b85e3a61ea8",
    },
    Case {
        name: "multiply 1024 x 1024",
        op: Op::Mult,
        x: "f5cb4493b5a0553b42542adaa7a6d4a32bb32709e74518ee49690da8caa4da0bbd6044590ed3f61373bd4058dc096a9e3cff61a65c1ff9ee0c6978b0abd67e5d409d120b134cf1331e885e3dc9e458821c38bdd1df8e0415bcf99dbb60086dce99b3f4597639189d0effaa7ef1954a03f9d518db5df6d90041b73a8d0866540b",
        y: "93391668b8aad1f0e2c499c9666fe1313a39373d15c3a32829017376ac36ee8a9c79a217fca77505c3cd9bb02d99c493153829be09eae0234de636775da0a79254582571a9d652d0c302bd1c3611ce22e8040d8a91e5f4c14ae3d1720ab14a96159f66db07127ae85bbd37dd9ece1aa0519bb4344d2ef0f5b13edca262d3d587",
        m: "",
        z: "8d5a882719f52b1981a6c26f661e4914814fee7ce9d73d2591f4ecab35008914c21896e908823a810bfc7e8982df7f175ecac06ca611d4bbd4fd9f9b4b9aa27e2bb6000e31ea8a25a7d1836254403bfd80c9c6a1db2130e66431732efe98d4087d890b06ec0e0392920418d77eec8c19ef8b15ad1a062b08deef390f52e1f533e0e499467cbecd8405291d45ca257da598c1047f411eab5890893021fe30c10ebc040307bb51294d839b1eb725571e46cfebd0945b295c6306556e8f664a2724fc586a7f1fe1855d29e87ef38c491a752d9842d44ecfcf7f2bd6eb30f1ca70595e284ee1d7cfe37713d03e6dc9cd82df79ae0fa20305bc219170f3d60cf478cd",
    },
];

/// Turns a big-endian hex string into little-endian limbs, returning the count.
fn limbs(hex: &str, out: &mut [u32]) -> usize {
    out.fill(0);
    let mut written = 0;
    let mut end = hex.len();
    while end > 0 && written < out.len() {
        let start = end.saturating_sub(8);
        let mut value = 0u32;
        for byte in hex[start..end].bytes() {
            let digit = match byte {
                b'0'..=b'9' => byte - b'0',
                b'a'..=b'f' => byte - b'a' + 10,
                other => panic!("not a hex digit: {}", other as char),
            };
            value = (value << 4) | digit as u32;
        }
        out[written] = value;
        written += 1;
        end = start;
    }
    written
}

/// Runs one case, prints the verdict and how long it took.
fn measure(rsa: &Rsa, serial: &mut UsbSerialJtag, case: &Case, note: &str) -> bool {
    let mut x = [0u32; MAX_WORDS];
    let mut y = [0u32; MAX_WORDS];
    let mut m = [0u32; MAX_WORDS];
    let mut expected = [0u32; 2 * MAX_WORDS];
    let mut out = [0u32; 2 * MAX_WORDS];

    let x_len = limbs(case.x, &mut x);
    let y_len = limbs(case.y, &mut y);
    let m_len = limbs(case.m, &mut m);
    let expected_len = limbs(case.z, &mut expected);
    let words = match case.op {
        Op::Mult => x_len.max(y_len),
        _ => x_len.max(y_len).max(m_len),
    };

    let started = delay::micros();
    let (ok, produced) = match case.op {
        Op::ExpMod => (
            rsa.exp_mod(&x[..words], &y[..words], &m[..words], &mut out),
            words,
        ),
        Op::ModMult => (
            rsa.mod_multiply(&x[..words], &y[..words], &m[..words], &mut out),
            words,
        ),
        Op::Mult => match rsa.multiply(&x[..words], &y[..words], &mut out) {
            Some(len) => (true, len),
            None => (false, 0),
        },
    };
    let elapsed = delay::micros() - started;

    let matched =
        ok && produced >= expected_len && out[..expected_len] == expected[..expected_len];
    let _ = writeln!(
        serial,
        "{:<26} {:>3} words {:>10} us  {} {}\r\n",
        case.name,
        words,
        elapsed,
        if matched { "ok" } else { "MISMATCH" },
        note
    );
    matched
}

#[main]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();
    let mut serial = UsbSerialJtag::init(dp.USB_DEVICE, &dp.HP_SYS_CLKRST, &dp.LP_AON_CLKRST);
    let rsa = Rsa::init(dp.RSA, &dp.HP_SYS_CLKRST);

    // The machine timer starts at a conservative rate, which would make every
    // number below ten percent off; take the real one from the clock tree first.
    let efuse = Efuse::init(dp.EFUSE);
    let clocks = ClockTree::init_from_efuse(dp.HP_SYS_CLKRST, dp.LP_AON_CLKRST, &efuse);
    let boot_mhz = clocks.cpu_hz() / 1_000_000;
    let machine_timer = MachineTimer::init(clocks.cpu_hz());

    let _ = writeln!(
        serial,
        "\r\nRSA accelerator, {} known answers, CPU {} MHz\r\n",
        CASES.len(),
        boot_mhz
    );

    let mut failures = 0u32;
    for case in &CASES {
        if !measure(&rsa, &mut serial, case, "") {
            failures += 1;
        }
    }
    let _ = writeln!(
        serial,
        "{} of {} passed\r\n",
        CASES.len() - failures as usize,
        CASES.len()
    );

    // The block's clock follows the CPU's, so the expensive case is measured
    // again at the CPLL's top step. This is also where the manual's
    // acceleration option is compared with the default: constant time on (the
    // reset value) takes the same time whatever the exponent holds.
    let cpll_mhz = clocks.sources().cpll_hz / 1_000_000;
    if cpll_mhz > boot_mhz {
        // SAFETY: the CPLL is already at `cpll_hz` and gated on, and the chain
        // the switch builds keeps MEM at CPU/2 and APB at CPU/4, which the flash
        // and the peripherals here already run at or below.
        unsafe { clocks.set_cpu_frequency(cpll_mhz) };
        // A second `init` only records the new rate; the guard holds no state.
        let _machine_timer = MachineTimer::init(clocks.cpu_hz());
        let _ = machine_timer;
        let _ = writeln!(serial, "CPU {} MHz\r\n", cpll_mhz);

        measure(&rsa, &mut serial, &CASES[1], "constant time on");
        rsa.set_constant_time(false);
        measure(&rsa, &mut serial, &CASES[1], "constant time off");
        rsa.set_constant_time(true);
    }

    loop {
        delay::delay_ms(1_000);
    }
}
