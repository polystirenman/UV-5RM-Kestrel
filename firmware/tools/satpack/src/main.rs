//! Packs satellites into the radio's 5120-byte table.
//! Input lines: NAME|rx_MHz|tx_MHz|rx_tone|tx_tone|TLE line 1|TLE line 2
//! (tones in tenths of Hz, 0 = none; tx 0 = receive only).
use sgp4mini::{days_since_j2000_from_tle_epoch, Constants, Elements, Record, RECORD_SIZE, TABLE_BYTES};

fn f(s: &str) -> f64 { s.trim().parse().unwrap() }
fn exp(s: &str) -> f64 {
    // " 12345-3" -> 0.12345e-3
    let s = s.trim();
    if s.is_empty() { return 0.0; }
    let (sign, s) = if let Some(r) = s.strip_prefix('-') { (-1.0, r) } else { (1.0, s.trim_start_matches('+')) };
    let (m, e) = s.split_at(s.len() - 2);
    sign * format!("0.{m}").parse::<f64>().unwrap() * 10f64.powi(e.parse::<i32>().unwrap())
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut out = vec![0xFFu8; TABLE_BYTES];
    for (i, line) in std::fs::read_to_string(&a[1]).unwrap().lines().filter(|l| !l.trim().is_empty()).enumerate() {
        let p: Vec<&str> = line.split('|').collect();
        let (l1, l2) = (p[5], p[6]);
        let deg = std::f64::consts::PI / 180.0;
        let el = Elements {
            epoch_days_j2000: days_since_j2000_from_tle_epoch(l1[18..20].parse().unwrap(), f(&l1[20..32])),
            inclination: f(&l2[8..16]) * deg,
            right_ascension: f(&l2[17..25]) * deg,
            eccentricity: f(&format!("0.{}", &l2[26..33])),
            argument_of_perigee: f(&l2[34..42]) * deg,
            mean_anomaly: f(&l2[43..51]) * deg,
            mean_motion: f(&l2[52..63]) * 2.0 * std::f64::consts::PI / 1440.0,
            drag_term: exp(&l1[53..61]),
        };
        let c = Constants::new(&el).expect("elements");
        let mut name = [0u8; 10];
        for (j, b) in p[0].bytes().take(10).enumerate() { name[j] = b; }
        let r = Record {
            name,
            rx_freq_hz: (f(p[1]) * 1e6).round() as u32,
            tx_freq_hz: (f(p[2]) * 1e6).round() as u32,
            rx_tone: p[3].trim().parse().unwrap(),
            tx_tone: p[4].trim().parse().unwrap(),
            epoch_days_j2000: el.epoch_days_j2000,
            constants: c,
        };
        r.encode(&mut out[i * RECORD_SIZE..]);
        let back = Record::decode(&out[i * RECORD_SIZE..(i + 1) * RECORD_SIZE]).expect("decode");
        println!("{:10} rx {} tx {} epoch {:.3}", back.name_str(), back.rx_freq_hz, back.tx_freq_hz, back.epoch_days_j2000);
    }
    std::fs::write(&a[2], out).unwrap();
}
