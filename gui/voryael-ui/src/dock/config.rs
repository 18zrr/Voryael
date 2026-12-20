//! Dock-local overrides for Noctalia's placement, material and behavior fields.
//! The schema is also the wire order and the range check for ZP9.
use super::model::{Order, CAP};
macro_rules! options {
    ($($name:ident: $val:literal ..= $max:literal),+ $(,)?) => {
        /// Local dock policy. Legacy visual fields stay in Style and Details.
        #[derive(Clone,Copy,PartialEq,Eq,Debug)]
        pub struct Config { pub pins:Order, $(pub $name:u8),+ }
        impl Config {
            pub const DEFAULT: Self=Self{pins:Order::DEFAULT,$($name:$val),+};
            pub const SIZE:usize=CAP+[$($max),+].len();
            /// Serialize validated local values, never Rust struct padding.
            pub fn bytes(self)->[u8;Self::SIZE] {
                let mut out=[0;Self::SIZE];
                out[..CAP].copy_from_slice(&self.pins.0);
                out[CAP..].copy_from_slice(&[$(self.$name),+]);
                out
            }
            /// Reject truncation, unknown enum values and trailing data.
            pub fn decode(bytes:&[u8])->Option<Self>{
                let pins=Order::decode(bytes.get(..CAP)?)?;
                let &[$($name),+]=&bytes[CAP..] else{return None};
                if $($name>$max)||+ {return None}
                Some(Self{pins,$($name),+})
            }
        }
    }
}
options! {
    size:3..=10, padding:2..=8, ends:2..=8, tray:1..=1, spaces:1..=1, output:0..=2,
    finish:0..=4, opacity:7..=10, blur:2..=3, liquid:2..=4, bend:2..=3,
    shadow:1..=1, border:0..=1, indicator:0..=2, reflection:1..=1,
    zoom:1..=1, strength:7..=16, profile:0..=4, speed:14..=40, lift:2..=4,
    launch:1..=1, slide:22..=60, reduce:0..=1, attention:1..=1,
    smart:0..=1, fullscreen:1..=1, delay:15..=100, badges:1..=1,
    previews:1..=1, running:1..=1, local:0..=1, material_icons:1..=1,
}
impl Config {
    /// Convert a dock profile to ticks, respecting accessibility overrides.
    pub fn duration(self, standard: u64) -> u64 {
        if standard == 0 || self.reduce != 0 {
            return 0;
        }
        match self.profile {
            1 => 24,
            2 => 8,
            3 => 0,
            4 => self.speed.max(1) as u64,
            _ => standard,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reduce_precedes_custom_profile() {
        for profile in 0..=4 {
            let mut cfg = Config {
                profile,
                speed: 30,
                ..Config::DEFAULT
            };
            assert_eq!(cfg.duration(14), [14, 24, 8, 0, 30][profile as usize]);
            assert_eq!(cfg.duration(0), 0);
            cfg.reduce = 1;
            assert_eq!(cfg.duration(14), 0);
        }
    }
    #[test]
    fn strict_local_record() {
        let mut b = Config::DEFAULT.bytes();
        assert_eq!(Config::decode(&b), Some(Config::DEFAULT));
        assert!(Config::decode(&b[1..]).is_none());
        for i in CAP..b.len() {
            let old = b[i];
            b[i] = 255;
            assert!(Config::decode(&b).is_none());
            b[i] = old;
        }
    }
}
