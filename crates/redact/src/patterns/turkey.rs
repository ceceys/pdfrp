//! The Turkey pattern set, numbers that identify people and businesses in Turkish documents: identity
//! numbers (T.C. Kimlik No), tax numbers (VKN), Turkish IBANs, Turkish phone numbers and vehicle
//! registration plates. Numbers with a check digit match only when the check holds.

use std::ops::Range;

use super::{iban, labelled_with};

/// The digits of a number standing alone at `i`: exactly `N` ASCII digits, with no letter or
/// digit touching either end, and no decimal point or comma joining it to more digits (the
/// "12345678901" of "12345678901,50" is an amount).
fn standalone_digits<const N: usize>(s: &[char], i: usize) -> Option<[u32; N]> {
    let before = i.checked_sub(1).and_then(|p| s.get(p));
    if before.is_some_and(|c| c.is_alphanumeric()) || decimal_before(s, i) {
        return None;
    }
    let mut out = [0u32; N];
    for (k, slot) in out.iter_mut().enumerate() {
        let c = s.get(i.checked_add(k)?)?;
        if !c.is_ascii_digit() {
            return None;
        }
        *slot = c.to_digit(10)?;
    }
    let end = i.checked_add(N)?;
    if s.get(end).is_some_and(|c| c.is_alphanumeric()) || decimal_after(s, end) {
        return None;
    }
    Some(out)
}

/// Whether a decimal point or comma right before `i` follows a digit ("1,|2345").
fn decimal_before(s: &[char], i: usize) -> bool {
    let at = |back: usize| i.checked_sub(back).and_then(|p| s.get(p));
    at(1).is_some_and(|c| matches!(c, '.' | ',')) && at(2).is_some_and(char::is_ascii_digit)
}

/// Whether a decimal point or comma at `end` goes on to a digit ("2345|,50").
fn decimal_after(s: &[char], end: usize) -> bool {
    s.get(end).is_some_and(|c| matches!(c, '.' | ',')) && s.get(end.saturating_add(1)).is_some_and(char::is_ascii_digit)
}

/// Whether `d` is a T.C. identity number: eleven digits, the first not 0; the tenth is seven
/// times the sum of the 1st, 3rd, 5th, 7th and 9th digits less the sum of the 2nd, 4th, 6th and
/// 8th, modulo 10; the eleventh is the sum of the first ten, modulo 10.
pub(super) fn identity_number_valid(d: &[u32; 11]) -> bool {
    let [d1, d2, d3, d4, d5, d6, d7, d8, d9, d10, d11] = *d;
    let odd = i64::from(d1 + d3 + d5 + d7 + d9);
    let even = i64::from(d2 + d4 + d6 + d8);
    let tenth = (7 * odd - even).rem_euclid(10);
    let sum: u32 = d.iter().take(10).sum();
    d1 != 0 && tenth == i64::from(d10) && sum % 10 == d11
}

/// A T.C. identity number (T.C. Kimlik No) at `i`.
pub(super) fn identity_number(s: &[char], i: usize) -> Option<usize> {
    let d = standalone_digits::<11>(s, i)?;
    identity_number_valid(&d).then_some(11)
}

/// Whether `d` is a tax identification number (Vergi Kimlik Numarası) by the VKN check digit:
/// for each of the first nine digits, counting k from 0, t = (digit + 9 − k) mod 10, and it adds 9
/// when t is 9, else t·2^(9−k) mod 9; the tenth digit is (10 − sum mod 10) mod 10.
pub(super) fn tax_number_valid(d: &[u32; 10]) -> bool {
    let mut sum = 0u32;
    for (k, digit) in (0u32..).zip(d.iter().take(9)) {
        let t = (digit + 9 - k) % 10;
        sum += if t == 9 { 9 } else { (t << (9 - k)) % 9 };
    }
    d.get(9).is_some_and(|last| (10 - sum % 10) % 10 == *last)
}

/// A tax identification number (VKN) at `i`.
pub(super) fn tax_number(s: &[char], i: usize) -> Option<usize> {
    let d = standalone_digits::<10>(s, i)?;
    tax_number_valid(&d).then_some(10)
}

/// A Turkish IBAN at `i`: TR, two check digits and 22 more digits, compact or in groups of four,
/// valid modulo 97 (read by the general IBAN pattern, which knows the length).
pub(super) fn turkish_iban(s: &[char], i: usize) -> Option<usize> {
    if !(matches!(s.get(i), Some('T' | 't')) && matches!(s.get(i.saturating_add(1)), Some('R' | 'r'))) {
        return None;
    }
    let n = iban(s, i)?;
    let rest = s.get(i.checked_add(2)?..i.checked_add(n)?)?;
    rest.iter().all(|c| c.is_ascii_digit() || *c == ' ').then_some(n)
}

/// Separators between the digit groups of a phone number, one at a time.
const PHONE_SEPS: [char; 4] = [' ', '\u{a0}', '-', '.'];

/// Words that label an unseparated number without a trunk 0 as a phone number ("Cep: 5321234567").
const PHONE_LABELS: [&str; 11] = ["tel", "telefon", "tlf", "cep", "gsm", "mobil", "faks", "fax", "phone", "mobile", "cell"];

/// The most digits one group holds: 0090 and ten national digits, run together.
const MAX_GROUP_DIGITS: usize = 14;

/// The most groups read from a run: "00 90 (0) 532 12 34 567" has seven, so a run of more is cut.
const MAX_GROUPS: usize = 8;

/// A group of digits in a phone number: where its digits are, and whether it is in parentheses.
#[derive(Clone, Debug)]
struct Group {
    digits: Range<usize>,
    paren: bool,
    /// What joins this group to the next one: a separator, `(` or `)`; `None` at the end of the run.
    joint: Option<char>,
}

/// The digit groups of a run from `k`: a group may stand in parentheses, and groups are joined by
/// one separator, or run straight into or out of a parenthesis. The run ends before an unclosed
/// parenthesis, a group of more than [`MAX_GROUP_DIGITS`] digits or after [`MAX_GROUPS`] groups.
fn phone_groups(s: &[char], mut k: usize) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    while groups.len() < MAX_GROUPS {
        let paren = s.get(k) == Some(&'(');
        let first = k + usize::from(paren);
        let len = s.get(first..).unwrap_or_default().iter().take(MAX_GROUP_DIGITS + 1).take_while(|c| c.is_ascii_digit()).count();
        let j = first + len;
        if len == 0 || len > MAX_GROUP_DIGITS || paren && s.get(j) != Some(&')') {
            break;
        }
        k = j + usize::from(paren);
        let joint = match s.get(k) {
            Some(c) if PHONE_SEPS.contains(c) && s.get(k + 1).is_some_and(|n| n.is_ascii_digit() || *n == '(') => Some(*c),
            Some('(') => Some('('),
            Some(c) if paren && c.is_ascii_digit() => Some(')'),
            _ => None,
        };
        groups.push(Group { digits: first..j, paren, joint });
        match joint {
            Some('(' | ')') => {}
            Some(_) => k += 1,
            None => break,
        }
    }
    groups
}

/// Whether the word before the space at `i − 1` is a number ("34", "(0)", "+49"): (a number, a
/// country code with its `+`).
fn number_before(s: &[char], i: usize) -> (bool, bool) {
    let Some(space) = i.checked_sub(1) else { return (false, false) };
    let mut j = space;
    while j > 0 && space - j < 32 && s.get(j - 1).is_some_and(|c| !c.is_whitespace()) {
        j -= 1;
    }
    let word = s.get(j..space).unwrap_or_default();
    let number = word.iter().any(char::is_ascii_digit) && word.iter().all(|c| c.is_ascii_digit() || "+()-./".contains(*c));
    (number, number && word.first() == Some(&'+'))
}

/// Where the ten-digit national number starts in `d`, the digits of the run: after a country
/// code (+90 or 0090) and a trunk 0, each optional. `None` unless exactly ten digits are left and
/// they start with 2, 3 or 4 (fixed lines, by area code) or 5 (mobiles).
fn national_start(d: &[u8], plus: bool) -> Option<usize> {
    let mut at = if plus {
        if !d.starts_with(b"90") {
            return None;
        }
        2
    } else if d.starts_with(b"0090") {
        4
    } else {
        0
    };
    if d.get(at) == Some(&b'0') {
        at += 1;
    }
    (d.len() == at + 10 && matches!(d.get(at), Some(b'2'..=b'5'))).then_some(at)
}

/// Whether the groups are laid out as a Turkish phone number writes them, given where the
/// national number starts: it is one run, or its first group is the three-digit area code and the
/// rest are groups of two digits or more ("532 123 45 67", "532 1234567"); and only the area code
/// (with its trunk 0 or without) or a lone trunk 0 stands in parentheses.
fn phone_layout(groups: &[Group], national: usize) -> bool {
    let mut start = 0usize;
    let mut inner: Vec<usize> = Vec::new();
    for g in groups {
        let len = g.digits.len();
        if g.paren {
            let area = start == national && len == 3;
            let trunk_area = start + 1 == national && len == 4;
            let trunk = start + 1 == national && len == 1;
            if !(area || trunk_area || trunk) {
                return false;
            }
        }
        if start > national {
            inner.push(start - national);
        }
        start += len;
    }
    let Some((&first, _)) = inner.split_first() else { return true };
    let mut ends = inner.iter().copied().chain(std::iter::once(10));
    let mut previous = ends.next().unwrap_or(10);
    first == 3
        && ends.all(|e| {
            let wide = e >= previous + 2;
            previous = e;
            wide
        })
}

/// The digits of `groups` as bytes.
fn group_digits(s: &[char], groups: &[Group]) -> Option<Vec<u8>> {
    let mut d = Vec::new();
    for g in groups {
        for c in s.get(g.digits.clone())? {
            d.push(u8::try_from(*c).ok()?);
        }
    }
    Some(d)
}

/// Where a phone number may start, from what is before `i`: (may start, only with its trunk 0
/// or country code). Not inside a word or a number, nor at a group that a hyphen or dot joins to
/// digits before it. After a number and a space ("34 0532 …", the page text's lines are joined
/// by a space) only a number with its trunk 0 or country code starts, and never one after a
/// country code ("+49 532 …").
fn phone_start(s: &[char], i: usize, c: char) -> (bool, bool) {
    let before = |back: usize| i.checked_sub(back).and_then(|p| s.get(p)).copied();
    let (b1, b2) = (before(1), before(2));
    let glued = if c == '(' { b1.is_some_and(|b| b.is_ascii_digit()) } else { b1.is_some_and(|b| b.is_alphanumeric() || b == '+') };
    let joined = b1.is_some_and(|b| b == '-' || b == '.') && b2.is_some_and(|b| b.is_ascii_digit());
    if glued || joined {
        return (false, false);
    }
    let (number, country_code) = if b1.is_some_and(|b| b == ' ' || b == '\u{a0}') { number_before(s, i) } else { (false, false) };
    (!country_code, number)
}

/// A Turkish phone number at `i`: mobile (5xx) or fixed line (area code 2xx–4xx), ten national
/// digits after an optional +90, 0090 or trunk 0, grouped by spaces, hyphens, dots or an area code
/// in parentheses. An unseparated number without a trunk 0 or country code needs a phone label
/// before it. Lines of the page text are joined by a space, so a run may go on into the next
/// line's number: the longest phone number its groups start with matches, cut only at a space.
pub(super) fn phone(s: &[char], i: usize) -> Option<usize> {
    let c = *s.get(i)?;
    let plus = c == '+';
    if !(plus || c == '(' || c.is_ascii_digit()) {
        return None;
    }
    let (starts, prefixed_only) = phone_start(s, i, c);
    if !starts {
        return None;
    }
    let groups = phone_groups(s, i + usize::from(plus));
    if plus && groups.first().is_none_or(|g| g.paren) {
        return None;
    }
    (1..=groups.len()).rev().find_map(|n| {
        let taken = groups.get(..n)?;
        let last = taken.last()?;
        // A shorter run is cut only at a space: a hyphen or dot joins groups of one number.
        if n < groups.len() && !matches!(last.joint, Some(' ' | '\u{a0}')) {
            return None;
        }
        let end = last.digits.end + usize::from(last.paren);
        if s.get(end).is_some_and(|c| c.is_alphanumeric()) || decimal_after(s, end) {
            return None;
        }
        let national = national_start(&group_digits(s, taken)?, plus)?;
        if prefixed_only && national == 0 {
            return None;
        }
        let unseparated = national == 0 && n == 1;
        (phone_layout(taken, national) && (!unseparated || labelled_with(s, i, &PHONE_LABELS))).then_some(end - i)
    })
}

/// One optional separator between the parts of a plate: a space, a no-break space or a hyphen.
fn plate_sep(s: &[char], k: usize) -> usize {
    usize::from(s.get(k).is_some_and(|c| matches!(c, ' ' | '\u{a0}' | '-')))
}

/// How many of `pred` run from `k`, counting at most `max + 1`.
fn run_of(s: &[char], k: usize, max: usize, pred: impl Fn(&char) -> bool) -> usize {
    s.get(k..).unwrap_or_default().iter().take(max + 1).take_while(|c| pred(c)).count()
}

/// A Turkish vehicle registration plate at `i`: the province code 01 to 81, then one letter and
/// four or five digits ("34 A 1234", "34 A 12345"), two letters and three or four ("06 AB 123",
/// "06 AB 1234"), or three letters and two or three ("35 ABC 12", "35 ABC 123"). The parts are
/// separated by a space or a hyphen, or written together. Other plate formats are not matched.
pub(super) fn plate(s: &[char], i: usize) -> Option<usize> {
    if i.checked_sub(1).and_then(|p| s.get(p)).is_some_and(|c| c.is_alphanumeric()) || decimal_before(s, i) {
        return None;
    }
    // `to_digit` takes ASCII digits only.
    let tens = s.get(i)?.to_digit(10)?;
    let ones = s.get(i.checked_add(1)?)?.to_digit(10)?;
    if !(1..=81).contains(&(tens * 10 + ones)) {
        return None;
    }
    let mut k = i + 2;
    k += plate_sep(s, k);
    let letters = run_of(s, k, 3, char::is_ascii_uppercase);
    k += letters;
    k += plate_sep(s, k);
    let digits = run_of(s, k, 5, char::is_ascii_digit);
    k += digits;
    let matched = matches!((letters, digits), (1, 4 | 5) | (2, 3 | 4) | (3, 2 | 3));
    if !matched || s.get(k).is_some_and(|c| c.is_alphanumeric()) || decimal_after(s, k) {
        return None;
    }
    Some(k - i)
}

#[cfg(test)]
mod tests {
    use super::super::{Pattern, PatternSet, find, find_any};
    use super::*;

    fn found(p: Pattern, s: &str) -> Vec<String> {
        let c: Vec<char> = s.chars().collect();
        find(p, &c).into_iter().map(|r| c[r].iter().collect()).collect()
    }

    fn digits<const N: usize>(s: &str) -> [u32; N] {
        let v: Vec<u32> = s.chars().map(|c| c.to_digit(10).unwrap()).collect();
        v.try_into().unwrap()
    }

    // Test numbers are made up: each was built from an arbitrary stem with the check digits
    // worked out by hand and with a separate script, never taken from a person or a company.

    #[test]
    fn identity_number_check_digits() {
        for valid in ["12345678950", "98765432150", "24681357994", "13579246816", "50000000746"] {
            assert!(identity_number_valid(&digits(valid)), "{valid}");
        }
        // One check digit off, the first digit 0 (both checks hold otherwise), digits swapped.
        for invalid in ["12345678951", "12345678940", "01234567840", "21345678950", "11111111111"] {
            assert!(!identity_number_valid(&digits(invalid)), "{invalid}");
        }
    }

    #[test]
    fn identity_numbers_match_alone_and_only_when_valid() {
        assert_eq!(
            found(Pattern::TrIdentity, "T.C. Kimlik No: 12345678950, eşi 98765432150; TCKN:24681357994."),
            ["12345678950", "98765432150", "24681357994"]
        );
        // Not valid, too short or long, glued to letters or digits, or the digits of an amount.
        assert_eq!(
            found(Pattern::TrIdentity, "12345678951 1234567895 123456789500 X12345678950 12345678950A 12345678950,25 TL 0,12345678950 01234567840"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn tax_number_check_digit() {
        for valid in ["9876543217", "0246813572", "1357924685", "5550001112", "0000001237", "1234567890"] {
            assert!(tax_number_valid(&digits(valid)), "{valid}");
        }
        for invalid in ["9876543218", "0246813570", "1357924684", "1111111111", "1234567891"] {
            assert!(!tax_number_valid(&digits(invalid)), "{invalid}");
        }
    }

    #[test]
    fn tax_numbers_match_alone_and_only_when_valid() {
        assert_eq!(
            found(Pattern::TrTaxId, "Vergi No: 9876543217 (Kadıköy V.D.), VKN 0246813572; ödeme 1357924685."),
            ["9876543217", "0246813572", "1357924685"]
        );
        assert_eq!(found(Pattern::TrTaxId, "9876543218 987654321 98765432170 V9876543217 9876543217,00 12.9876543217"), Vec::<String>::new());
    }

    #[test]
    fn turkish_ibans_compact_or_in_groups_of_four() {
        assert_eq!(
            found(
                Pattern::TrIban,
                "IBAN: TR94 0009 9000 0000 0001 2345 67, eski hesap TR250009901234567890123456; tr94 0009 9000 0000 0001 2345 67."
            ),
            ["TR94 0009 9000 0000 0001 2345 67", "TR250009901234567890123456", "tr94 0009 9000 0000 0001 2345 67"]
        );
        // A wrong check digit, a changed digit, a short one, another country, a letter in the
        // account, spaces in the wrong place, a glued tail.
        for s in [
            "TR95 0009 9000 0000 0001 2345 67",
            "TR94 0009 9000 0000 0001 2345 68",
            "TR94 0009 9000 0000 0001 2345 6",
            "DE89 3704 0044 0532 0130 00",
            "TR94 0009 9000 0000 0001 2345 6A",
            "TR94 000 99000 0000 0001 2345 67",
            "TR94000990000000000123456700",
        ] {
            assert_eq!(found(Pattern::TrIban, s), Vec::<String>::new(), "{s}");
        }
    }

    #[test]
    fn turkish_phone_numbers_in_every_usual_form() {
        let numbers = [
            "0532 123 45 67",
            "0 532 123 45 67",
            "+90 532 123 45 67",
            "+90 (532) 123 45 67",
            "+90 (0532) 123 45 67",
            "+90-532-123-45-67",
            "+905321234567",
            "0090 532 123 45 67",
            "00905321234567",
            "05321234567",
            "(0532) 123 45 67",
            "0 (532) 123 45 67",
            "0532-123-45-67",
            "0532.123.45.67",
            "0532 123 4567",
            "0532 1234567",
            "532 123 45 67",
            "(532) 123 45 67",
            "0212 345 67 89",
            "(0212) 345 67 89",
            "0 (312) 456 78 90",
            "+90 232 456 78 90",
            "0090 (216) 345 67 89",
            "0\u{a0}532\u{a0}123\u{a0}45\u{a0}67",
        ];
        for n in numbers {
            assert_eq!(found(Pattern::TrPhone, &format!("Tel: {n}.")), [n], "{n}");
            assert_eq!(found(Pattern::TrPhone, &format!("İletişim ({n}) için")), [n], "in parentheses: {n}");
        }
        // Unseparated without a trunk 0 only after a phone label.
        assert_eq!(found(Pattern::TrPhone, "Cep: 5321234567, GSM 5331234567, no 5341234567"), ["5321234567", "5331234567"]);
    }

    #[test]
    fn what_is_not_a_turkish_phone_number() {
        for s in [
            // Wrong length, first national digit, country code; a group of one; a misplaced parenthesis.
            "0532 123 45 6",
            "0532 123 45 678",
            "0632 123 45 67",
            "0132 123 45 67",
            "+91 532 123 45 67",
            "+49 532 123 45 67",
            "0532 1 2 3 4 5 6 7",
            "53 21 23 45 67",
            "0532123 4567",
            "0532 (123) 45 67",
            "+(90) 532 123 45 67",
            // Amounts, dates and other numbers.
            "3.456.789.012",
            "12.345.678,90",
            "01.10.2026",
            "2026-10-01",
            "4111 1111 1111 1111",
            "x05321234567",
            "05321234567x",
            "0532 123 45 67,50",
            "0532-123-45-67-89",
        ] {
            assert_eq!(found(Pattern::TrPhone, s), Vec::<String>::new(), "{s}");
        }
        // The tail of a Turkish IBAN is never a phone number.
        assert_eq!(found(Pattern::TrPhone, "TR94 0009 9000 0000 0001 2345 67 ve TR25 0009 9012 3456 7890 1234 56"), Vec::<String>::new());
    }

    #[test]
    fn phone_numbers_next_to_other_numbers() {
        // The page text joins lines with a space: a number at the end of one line runs into the
        // next line's, which is cut off at the space; a number before a phone number is left.
        assert_eq!(found(Pattern::TrPhone, "Tel: 0532 123 45 67 34 ABC 123"), ["0532 123 45 67"]);
        assert_eq!(found(Pattern::TrPhone, "Yaş 34 0532 123 45 67"), ["0532 123 45 67"]);
        assert_eq!(found(Pattern::TrPhone, "0532 123 45 67 0533 765 43 21"), ["0532 123 45 67", "0533 765 43 21"]);
        assert_eq!(
            found(Pattern::TrPhone, "0532 123 45 67 - 0212 345 67 89 / 0533 765 43 21"),
            ["0532 123 45 67", "0212 345 67 89", "0533 765 43 21"]
        );
        // Groups joined by a hyphen or a dot belong to one number, which is not cut.
        assert_eq!(found(Pattern::TrPhone, "12-0532-123-45-67 12.0532.123.45.67"), Vec::<String>::new());
    }

    #[test]
    fn plates_in_the_matched_combinations() {
        assert_eq!(
            found(Pattern::TrPlate, "Araç: 34 A 1234, 06 AB 123, 06 AB 1234, 35 ABC 12, 35 ABC 123, 01-AB-123, 81ZZ999 ve 16 KL 4567."),
            ["34 A 1234", "06 AB 123", "06 AB 1234", "35 ABC 12", "35 ABC 123", "01-AB-123", "81ZZ999", "16 KL 4567"]
        );
        // One letter and five digits, with each separator or none.
        assert_eq!(
            found(Pattern::TrPlate, "Araç: 34 A 12345, 06-B-54321, 35C10203 ve 81\u{a0}Z\u{a0}99999."),
            ["34 A 12345", "06-B-54321", "35C10203", "81\u{a0}Z\u{a0}99999"]
        );
        for s in [
            // Province code out of range or not two digits.
            "00 AB 123",
            "00 A 12345",
            "82 AB 123",
            "82 A 12345",
            "6 AB 123",
            // Combinations not matched: one letter with two, three or six digits, two letters
            // with two or five, three with four, four letters.
            "34 A 12",
            "34 A 123",
            "34 A 123456",
            "34 AB 12",
            "34 ABC 1234",
            "34 ABCD 12",
            "34 AB 12345",
            // Five digits running into an amount or more text.
            "34 A 12345,50",
            "34 A 12345X",
            // Lower case, Turkish letters, glued to more text.
            "34 ab 123",
            "34 ÇA 123",
            "X34 AB 123",
            "34 AB 123X",
            "134 AB 123",
        ] {
            assert_eq!(found(Pattern::TrPlate, s), Vec::<String>::new(), "{s}");
        }
    }

    #[test]
    fn the_turkey_set_marks_every_kind_once() {
        let text = "Ad: Deneme Kişi, TCKN 12345678950, VKN 9876543217, IBAN TR94 0009 9000 0000 0001 2345 67, \
                    Tel 0532 123 45 67, e-posta deneme.kisi@ornek.com.tr, plaka 34 ABC 123. Tarih 01.10.2026.";
        let c: Vec<char> = text.chars().collect();
        let hits: Vec<String> = find_any(PatternSet::Turkey.patterns(), &c).into_iter().map(|r| c[r].iter().collect()).collect();
        assert_eq!(
            hits,
            ["12345678950", "9876543217", "TR94 0009 9000 0000 0001 2345 67", "0532 123 45 67", "deneme.kisi@ornek.com.tr", "34 ABC 123"]
        );
    }
}
