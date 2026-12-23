use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    OneB,
    OneV,
    TwoA,
    TwoB,
    Three,
    Four,
    Five,
}

impl fmt::Display for Stage {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::OneB => "1б",
            Self::OneV => "1в",
            Self::TwoA => "2а",
            Self::TwoB => "2б",
            Self::Three => "3",
            Self::Four => "4",
            Self::Five => "5",
        })
    }
}
