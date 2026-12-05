use crate::models::BaseLesson;

/// Normalizes a class name for case-insensitive, whitespace-insensitive matching.
pub fn normalize_class_key(value: &str) -> String {
    value
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassIndexEntry {
    pub file_name: String,
    pub class_names: Vec<String>,
}

/// Parses `data/classes/index.html` (already decoded to UTF-8) into a list of
/// `(file_name, class_names)` entries, e.g. `("index0.html", ["1а", "1б", ...])`.
pub fn parse_classes_index(html: &str) -> Vec<ClassIndexEntry> {
    let mut entries = Vec::new();
    let lower = html.to_ascii_lowercase();
    let mut pos = 0;

    while let Some(href_rel) = lower[pos..].find("<a ") {
        let a_start = pos + href_rel;
        let Some(tag_end_rel) = lower[a_start..].find('>') else {
            break;
        };
        let tag_end = a_start + tag_end_rel + 1;
        let Some(close_rel) = lower[tag_end..].find("</a>") else {
            break;
        };
        let close_start = tag_end + close_rel;

        let tag_attr = &html[a_start..tag_end];
        let body = &html[tag_end..close_start];

        if let Some(file_name) = extract_index_filename(tag_attr) {
            // Body looks like: "\n1а, \n1б, \n... - C:\Users\...\index0.html"
            let classes_part = body.split(" - ").next().unwrap_or(body);
            let class_names: Vec<String> = classes_part
                .split(',')
                .map(clean_whitespace)
                .filter(|s| !s.is_empty())
                .collect();
            if !class_names.is_empty() {
                entries.push(ClassIndexEntry {
                    file_name,
                    class_names,
                });
            }
        }

        pos = close_start + 4;
    }

    entries
}

/// Finds the `indexN.html` filename for a given class name (case-insensitive).
pub fn find_class_file(entries: &[ClassIndexEntry], target_class: &str) -> Option<String> {
    let target_key = normalize_class_key(target_class);
    for entry in entries {
        if entry
            .class_names
            .iter()
            .any(|name| normalize_class_key(name) == target_key)
        {
            return Some(entry.file_name.clone());
        }
    }
    None
}

fn extract_index_filename(tag: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut search = 0;
    while let Some(idx) = lower[search..].find("index") {
        let start = search + idx;
        let rest = &lower[start + 5..];
        let digits_len = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
        if digits_len > 0 {
            let after_digits = &rest[digits_len..];
            if after_digits.starts_with(".html") {
                return Some(lower[start..start + 5 + digits_len + 5].to_string());
            }
            if after_digits.starts_with(".htm") {
                return Some(lower[start..start + 5 + digits_len + 4].to_string());
            }
        }
        search = start + 5;
    }
    None
}

/// Parses a `data/classes/indexN.html` page (decoded to UTF-8) for the given class
/// and Russian day name (e.g. `"Понедельник"`).
/// Returns `(canonical_class_name, lessons)` if the class and day are found.
pub fn parse_class_schedule_page(
    html: &str,
    target_class: &str,
    day_name: &str,
) -> Option<(String, Vec<BaseLesson>)> {
    let target_key = normalize_class_key(target_class);
    let target_day_lower = day_name.trim().to_lowercase();
    let lower = html.to_ascii_lowercase();

    let mut pos = 0;
    while let Some(h2_rel) = lower[pos..].find("<h2") {
        let h2_start = pos + h2_rel;
        let Some(h2_gt) = lower[h2_start..].find('>') else {
            break;
        };
        let h2_body_start = h2_start + h2_gt + 1;
        let Some(h2_close) = lower[h2_body_start..].find("</h2>") else {
            break;
        };
        let heading = clean_cell_html(&html[h2_body_start..h2_body_start + h2_close]);
        let heading_day = heading
            .split_once('-')
            .map(|(left, right)| (left.trim().to_lowercase(), right.trim().to_lowercase()));

        let is_matching_day = matches!(
            heading_day,
            Some((ref prefix, ref day)) if prefix == "день" && *day == target_day_lower
        );

        let after_h2 = h2_body_start + h2_close + 5;
        if is_matching_day && let Some(tbl_rel) = lower[after_h2..].find("<table") {
            let tbl_start = after_h2 + tbl_rel;
            if let Some(tbl_end_rel) = lower[tbl_start..].find("</table>") {
                let table_html = &html[tbl_start..tbl_start + tbl_end_rel + 8];
                return parse_day_table(table_html, &target_key);
            }
        }

        pos = after_h2;
    }

    None
}

fn parse_day_table(table_html: &str, target_key: &str) -> Option<(String, Vec<BaseLesson>)> {
    let rows = extract_rows(table_html);
    if rows.len() < 3 {
        return None;
    }

    // Row 0 has <TH ROWSPAN=2>#</TH> followed by <TH COLSPAN=2>ClassName</TH>...
    let header_cells = extract_cells(rows[0]);
    let mut class_col_idx = None;
    let mut canonical_name = String::new();

    // Skip cell 0 ("#")
    for (idx, cell) in header_cells.iter().skip(1).enumerate() {
        let name = clean_cell_html(cell);
        if normalize_class_key(&name) == target_key {
            class_col_idx = Some(idx);
            canonical_name = name;
            break;
        }
    }

    let col_idx = class_col_idx?;
    let subj_cell_idx = 1 + col_idx * 2;
    let room_cell_idx = 2 + col_idx * 2;

    let mut lessons = Vec::new();
    for row in rows.iter().skip(2) {
        let cells = extract_cells(row);
        if cells.is_empty() {
            continue;
        }
        let num_str = clean_cell_html(cells[0]);
        let Ok(num) = num_str.parse::<u8>() else {
            continue;
        };
        if num == 0 {
            continue;
        }

        let subject = cells
            .get(subj_cell_idx)
            .map(|c| clean_cell_html(c))
            .unwrap_or_default();
        let room = cells
            .get(room_cell_idx)
            .map(|c| clean_cell_html(c))
            .unwrap_or_default();

        lessons.push(BaseLesson { num, subject, room });
    }

    // Trim trailing empty lessons (matching app.js prepareLessons)
    if let Some(last_non_empty) = lessons
        .iter()
        .rposition(|l| !l.subject.is_empty() || !l.room.is_empty())
    {
        lessons.truncate(last_non_empty + 1);
    } else {
        lessons.clear();
    }

    Some((canonical_name, lessons))
}

fn extract_rows(table_html: &str) -> Vec<&str> {
    let lower = table_html.to_ascii_lowercase();
    let mut rows = Vec::new();
    let mut pos = 0;

    while let Some(tr_rel) = lower[pos..].find("<tr") {
        let tr_start = pos + tr_rel;
        let Some(gt) = lower[tr_start..].find('>') else {
            break;
        };
        let body_start = tr_start + gt + 1;
        let next_close = lower[body_start..].find("</tr>");
        let next_open = lower[body_start..].find("<tr");

        let end = match (next_close, next_open) {
            (Some(c), Some(o)) if o < c => body_start + o,
            (Some(c), _) => body_start + c,
            (None, Some(o)) => body_start + o,
            (None, None) => table_html.len(),
        };

        rows.push(&table_html[body_start..end]);
        pos = end;
    }

    rows
}

fn extract_cells(row_html: &str) -> Vec<&str> {
    let lower = row_html.to_ascii_lowercase();
    let mut cells = Vec::new();
    let mut pos = 0;

    while pos < lower.len() {
        let next_td = lower[pos..].find("<td");
        let next_th = lower[pos..].find("<th");
        let (cell_rel, close_tag) = match (next_td, next_th) {
            (Some(d), Some(h)) => {
                if d < h {
                    (d, "</td>")
                } else {
                    (h, "</th>")
                }
            }
            (Some(d), None) => (d, "</td>"),
            (None, Some(h)) => (h, "</th>"),
            (None, None) => break,
        };

        let cell_start = pos + cell_rel;
        let Some(gt) = lower[cell_start..].find('>') else {
            break;
        };
        let body_start = cell_start + gt + 1;
        let body_end = lower[body_start..]
            .find(close_tag)
            .map(|rel| body_start + rel)
            .unwrap_or(row_html.len());

        cells.push(&row_html[body_start..body_end]);
        pos = (body_end + close_tag.len()).min(row_html.len());
    }

    cells
}

/// Cleans a single HTML cell:
/// - `<br>` / `<BR>` / `<br/>` become subgroup separators (`" / "`)
/// - strips remaining HTML tags
/// - decodes common HTML entities (`&nbsp;`, `&amp;`, `&lt;`, `&gt;`, `&quot;`)
/// - collapses whitespace and filters empty subgroup parts
pub fn clean_cell_html(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let bytes = raw.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'<'
            && let Some(rel_end) = raw[i..].find('>')
        {
            let tag = &raw[i + 1..i + rel_end];
            let tag_name = tag.trim().trim_start_matches('/').to_ascii_lowercase();
            if tag_name == "br" || tag_name.starts_with("br ") || tag_name == "br/" {
                out.push('\n');
            }
            i += rel_end + 1;
            continue;
        }
        let Some(ch) = raw[i..].chars().next() else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }

    let decoded = out
        .replace("&nbsp;", " ")
        .replace("&NBSP;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace('\u{00a0}', " ");

    let parts: Vec<String> = decoded
        .split('\n')
        .map(clean_whitespace)
        .filter(|s| !s.is_empty())
        .collect();

    parts.join(" / ")
}

fn clean_whitespace(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_classes_index_fixture() {
        let raw = include_bytes!("../tests/fixtures/classes-index.html");
        let (decoded, _, _) = encoding_rs::WINDOWS_1251.decode(raw);
        let entries = parse_classes_index(&decoded);

        assert!(entries.len() >= 16);
        assert_eq!(
            find_class_file(&entries, "9а").as_deref(),
            Some("index6.html")
        );
        assert_eq!(
            find_class_file(&entries, "9А").as_deref(),
            Some("index6.html")
        );
        assert_eq!(
            find_class_file(&entries, "9и").as_deref(),
            Some("index7.html")
        );
        assert_eq!(
            find_class_file(&entries, "10 Матем").as_deref(),
            Some("index7.html")
        );
    }

    #[test]
    fn parses_real_subgroups_fixture() {
        let raw = include_bytes!("../tests/fixtures/classes-index7.html");
        let (decoded, _, _) = encoding_rs::WINDOWS_1251.decode(raw);

        let (name, lessons) = parse_class_schedule_page(&decoded, "9и", "Понедельник")
            .expect("9и should exist on Monday in index7.html");
        assert_eq!(name, "9и");

        let l1 = lessons.iter().find(|l| l.num == 1).unwrap();
        assert_eq!(l1.subject, "Англ.язык");
        assert_eq!(l1.room, "218");

        let l3 = lessons.iter().find(|l| l.num == 3).unwrap();
        assert_eq!(l3.subject, "Информатика / Англ.язык");
        assert_eq!(l3.room, "211а / 218");

        let (name_9v, lessons_9v) =
            parse_class_schedule_page(&decoded, "9в", "Понедельник").unwrap();
        assert_eq!(name_9v, "9в");
        let l2 = lessons_9v.iter().find(|l| l.num == 2).unwrap();
        assert_eq!(l2.subject, "Технология");
        assert_eq!(l2.room, "Техн.мальчики / Техн.девочки");
    }
}
