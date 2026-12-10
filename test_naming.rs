// Test naming convention: DLC_CaNhan_Snapshot -> DlcCaNhanSnapshot
// First segment: capitalize first char, lowercase rest (DLC -> Dlc)
// Remaining segments: preserve mixed case (CaNhan stays CaNhan)

fn to_pascal_case(s: &str) -> String {
    let parts: Vec<&str> = s.split('_').collect();
    if parts.is_empty() {
        return String::new();
    }

    // First part: capitalize first char, lowercase rest
    let first_part = if let Some(first_word) = parts.first() {
        let mut chars = first_word.chars();
        match chars.next() {
            None => String::new(),
            Some(first_char) => {
                let mut result = first_char.to_uppercase().to_string();
                result.push_str(&chars.as_str().to_lowercase());
                result
            }
        }
    } else {
        String::new()
    };

    // Remaining parts: preserve casing or capitalize if all lowercase
    let remaining_parts: String = parts[1..].iter().map(|word| {
        if word.chars().all(|c| c.is_lowercase() || !c.is_alphabetic()) {
            // All lowercase -> capitalize first char
            let mut chars = word.chars();
            match chars.next() {
                None => String::new(),
                Some(first) => first.to_uppercase().chain(chars).collect(),
            }
        } else {
            // Mixed case -> keep as is
            word.to_string()
        }
    }).collect();

    format!("{}{}", first_part, remaining_parts)
}

fn main() {
    // Test cases
    let tests = vec![
        ("DLC_CaNhan_Snapshot", "DlcCaNhanSnapshot"),
        ("DLC_CaNhan", "DlcCaNhan"),
        ("DM_TinhThanh", "DmTinhThanh"),
        ("DM_TinhThanh_Snapshot", "DmTinhThanhSnapshot"),
        ("flexcore_flex_users", "FlexcoreFlexUsers"),
        ("DLGD_KiemKe_TaiSan", "DlgdKiemKeTaiSan"),
    ];

    println!("Testing naming convention...\n");
    let mut all_pass = true;

    for (input, expected) in tests {
        let result = to_pascal_case(input);
        let pass = result == expected;
        all_pass &= pass;

        println!("{} {} -> {}",
            if pass { "✓" } else { "✗" },
            input,
            result
        );
        if !pass {
            println!("  Expected: {}", expected);
        }
    }

    println!("\n{}", if all_pass { "✅ All tests passed!" } else { "❌ Some tests failed" });
}
