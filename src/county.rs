#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct County {
    pub code: &'static str,
    pub name: &'static str,
}

pub const COUNTIES: [County; 22] = [
    County {
        code: "63000",
        name: "臺北市",
    },
    County {
        code: "65000",
        name: "新北市",
    },
    County {
        code: "68000",
        name: "桃園市",
    },
    County {
        code: "66000",
        name: "臺中市",
    },
    County {
        code: "67000",
        name: "臺南市",
    },
    County {
        code: "64000",
        name: "高雄市",
    },
    County {
        code: "10017",
        name: "基隆市",
    },
    County {
        code: "10018",
        name: "新竹市",
    },
    County {
        code: "10004",
        name: "新竹縣",
    },
    County {
        code: "10005",
        name: "苗栗縣",
    },
    County {
        code: "10007",
        name: "彰化縣",
    },
    County {
        code: "10008",
        name: "南投縣",
    },
    County {
        code: "10009",
        name: "雲林縣",
    },
    County {
        code: "10020",
        name: "嘉義市",
    },
    County {
        code: "10010",
        name: "嘉義縣",
    },
    County {
        code: "10013",
        name: "屏東縣",
    },
    County {
        code: "10002",
        name: "宜蘭縣",
    },
    County {
        code: "10015",
        name: "花蓮縣",
    },
    County {
        code: "10014",
        name: "臺東縣",
    },
    County {
        code: "10016",
        name: "澎湖縣",
    },
    County {
        code: "09020",
        name: "金門縣",
    },
    County {
        code: "09007",
        name: "連江縣",
    },
];

pub const QUICK_PICKS: [&str; 13] = [
    "65000", "66000", "64000", "63000", "68000", "67000", "10007", "10013", "10009", "10004",
    "10005", "10010", "10008",
];

pub fn by_code(code: &str) -> Option<County> {
    COUNTIES.iter().copied().find(|c| c.code == code)
}

fn normalize(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace() && !"，,。.!！?？~～「」".contains(*c))
        .map(|c| if c == '台' { '臺' } else { c })
        .collect()
}

pub fn parse(text: &str) -> Option<County> {
    let text = normalize(text);
    if text.is_empty() || text.chars().count() > 6 {
        return None;
    }
    if text == "馬祖" {
        return by_code("09007");
    }
    if text == "金門" {
        return by_code("09020");
    }
    if let Some(c) = COUNTIES.iter().find(|c| c.name == text) {
        return Some(*c);
    }
    let short: String = text.chars().take(2).collect();
    if text.chars().count() != 2 {
        return None;
    }
    let matches: Vec<&County> = COUNTIES
        .iter()
        .filter(|c| c.name.starts_with(&short))
        .collect();
    match matches.as_slice() {
        [one] => Some(**one),
        [_, _] if short == "新竹" || short == "嘉義" => COUNTIES
            .iter()
            .find(|c| c.name == format!("{short}市"))
            .copied(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(text: &str) -> Option<&'static str> {
        parse(text).map(|c| c.code)
    }

    #[test]
    fn accepts_common_spellings() {
        for text in ["台北", "臺北", "台北市", "臺北市", " 台北市 ", "台北市！"] {
            assert_eq!(code(text), Some("63000"), "{text}");
        }
        assert_eq!(code("高雄"), Some("64000"));
        assert_eq!(code("台東"), Some("10014"));
        assert_eq!(code("台東縣"), Some("10014"));
        assert_eq!(code("花蓮"), Some("10015"));
        assert_eq!(code("馬祖"), Some("09007"));
        assert_eq!(code("連江"), Some("09007"));
        assert_eq!(code("金門"), Some("09020"));
    }

    #[test]
    fn city_and_county_with_same_name() {
        assert_eq!(code("新竹"), Some("10018"));
        assert_eq!(code("新竹市"), Some("10018"));
        assert_eq!(code("新竹縣"), Some("10004"));
        assert_eq!(code("嘉義"), Some("10020"));
        assert_eq!(code("嘉義縣"), Some("10010"));
    }

    #[test]
    fn rejects_other_text() {
        for text in ["", "你好", "天氣", "台北市今天會下雨嗎", "北市", "新竹省"] {
            assert_eq!(code(text), None, "{text}");
        }
    }

    #[test]
    fn table_is_complete() {
        assert_eq!(COUNTIES.len(), 22);
        for c in QUICK_PICKS {
            assert!(by_code(c).is_some());
        }
    }
}
